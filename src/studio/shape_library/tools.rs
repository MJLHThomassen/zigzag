//! What an agent does with the shape library.
use super::{Key, ShapeLibrary, folder_label, folder_typed};
use crate::app::Studio;
use crate::mcp::ToolResult;
use serde_json::{Value, json};
use std::time::Duration;
use zigzag::geom::P;

const NO_SHAPE: &str = "there's no such shape in the library: list_library has their names";

impl ShapeLibrary {
    /// The name an agent knows it by: a pattern with the name of a shape
    /// says that it's the pattern.
    fn agent_name(&self, key: Key, name: &str) -> String {
        let twin = |k: &Key| self.pattern_id(*k).is_none() && self.name(*k) == self.name(key);
        if self.pattern_id(key).is_some() && self.list(None, "").iter().any(twin) {
            format!("{name} (pattern)")
        } else {
            name.to_owned()
        }
    }

    /// The shape an agent names: by its name as it's shown, or in English;
    /// one of the person's own first.
    fn named(&self, name: Option<&Value>) -> Result<Key, String> {
        let name = name.and_then(Value::as_str).ok_or("shape is required: its name")?;
        if let Some(raw) = name.strip_prefix("mine:")
            && let Ok(id) = u64::from_str_radix(raw, 16)
            && self.get(Key::Mine(id)).is_some()
        {
            return Ok(Key::Mine(id));
        }
        if name.starts_with("shape:") || name.starts_with("pattern:") {
            for (k, s) in super::STARTERS.iter().enumerate() {
                let key = Key::Starter(k);
                if Self::agent_key(key, s) == name {
                    return Ok(key);
                }
            }
        }
        self.of_name(name).ok_or_else(|| NO_SHAPE.to_string())
    }

    fn of_name(&self, name: &str) -> Option<Key> {
        let name = name.trim().to_lowercase();
        let all = self.list(None, "");
        // A displayed name wins over an English alias in another language.
        all.iter().copied().find(|&k| self.agent_name(k, self.name(k)).to_lowercase() == name)
            .or_else(|| all.iter().copied().find(|&k| {
                self.get(k).is_some_and(|s| self.agent_name(k, &s.name).to_lowercase() == name)
            }))
    }

    /// A name an agent gives a shape (`id`, once it's kept): one that's
    /// taken would leave the shape that has it out of an agent's reach.
    fn name_for(&self, name: &str, id: Option<u64>) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("name can't be empty".into());
        }
        match self.of_name(name).filter(|&k| id.is_none_or(|id| k != Key::Mine(id))) {
            None => Ok(()),
            Some(taken) => Err(format!(
                "there's already a shape called “{}” in the library ({}): give another name",
                self.agent_name(taken, self.name(taken)),
                if matches!(taken, Key::Mine(_)) { "the person's own" } else { "it comes with ZigZag" },
            )),
        }
    }

    fn mine_named(&self, name: Option<&Value>) -> Result<u64, String> {
        match self.named(name)? {
            Key::Mine(id) => Ok(id),
            Key::Starter(_) => {
                Err("that one comes with ZigZag: only the person's own shapes can be changed".into())
            }
        }
    }

    fn agent_key(key: Key, item: &super::Item) -> String {
        match key {
            Key::Mine(id) => format!("mine:{id:016x}"),
            Key::Starter(_) if item.id == 0 => format!("shape:{}", item.name),
            Key::Starter(_) => format!("pattern:{}", item.id),
        }
    }

    fn json(&self, key: Key) -> Value {
        let Some(s) = self.get(key) else { return Value::Null };
        let b = s.bounds();
        let mm = |v: f64| (v * 10.0).round() / 100.0;
        json!({
            "key": Self::agent_key(key, s),
            "name": self.agent_name(key, self.name(key)),
            "folder": folder_label(&s.folder),
            "mine": matches!(key, Key::Mine(_)),
            "width_mm": mm(b.width()),
            "height_mm": mm(b.height()),
        })
    }
}

impl Studio {
    pub(crate) fn tool_list_library(&mut self, args: &Value) -> Result<ToolResult, String> {
        if let Ok(Some(said)) | Err(said) = self.shapes.saved(Duration::ZERO) {
            self.ws.status = said;
        }
        let search = args.get("search").and_then(Value::as_str).unwrap_or("");
        let shapes: Vec<Value> =
            self.shapes.list(None, search).iter().map(|&k| self.shapes.json(k)).collect();
        let state = if self.shapes.file.as_ref().is_some_and(|f| f.saving()) {
            "pending"
        } else if self.shapes.save_error.is_some() {
            "failed"
        } else {
            "ready"
        };
        Ok(ToolResult::json(&json!({ "shapes": shapes, "save_status": state, "save_error": self.shapes.save_error })))
    }

    pub(crate) fn tool_add_from_library(&mut self, args: &Value) -> Result<ToolResult, String> {
        let key = self.shapes.named(args.get("shape"))?;
        let mm = |k: &str| match args.get(k).filter(|v| !v.is_null()) {
            None => Ok(None),
            Some(v) => match v.as_f64().filter(|v| v.is_finite() && v.abs() <= 2000.0) {
                Some(v) => Ok(Some(v)),
                None => Err(format!("{k} must be a number of mm, 2000 at most")),
            },
        };
        let at = P::new(mm("x_mm")?.unwrap_or(0.0) * 10.0, mm("y_mm")?.unwrap_or(0.0) * 10.0);
        let b = self.shapes.get(key).ok_or(NO_SHAPE)?.bounds();
        let scale = match (mm("width_mm")?, mm("height_mm")?) {
            (Some(_), Some(_)) => return Err("give width_mm or height_mm, not both: it keeps its proportions".into()),
            (Some(w), None) => w * 10.0 / b.width().max(1.0),
            (None, Some(h)) => h * 10.0 / b.height().max(1.0),
            (None, None) => 1.0,
        };
        if b.width().max(b.height()) * scale < 2.0 {
            return Err("a shape is at least 0.2 mm across".into());
        }
        let outline = args.get("outline").and_then(Value::as_bool).unwrap_or(false);
        let i = self.place_from_library(key, at, scale, outline).map_err(|e| format!("{e:#}"))?;
        self.replan_soon();
        Ok(ToolResult::json(&self.object_json(i)))
    }

    /// What an agent's told of a change to the library: the shape as it is
    /// now, and whether that's saved (`save_status`, as `list_library` has
    /// it). An error only if it isn't, and won't be.
    fn library_kept(&mut self, id: Key) -> Result<ToolResult, String> {
        // Bound the whole wait to a fraction of a frame. Never claim a
        // save while its change (or a later change) is unacknowledged.
        match self.shapes.saved(Duration::from_millis(8)) {
            Ok(None) => {}
            Ok(Some(said)) => self.ws.status = said,
            Err(said) => {
                self.ws.status = said.clone();
                return Err(said);
            }
        }
        // (Its file's still being written: the change is made, and isn't to
        // be made again.)
        let pending = self.shapes.file.as_ref().is_some_and(|f| f.saving());
        if let Some(e) = self.shapes.save_error.as_ref().filter(|_| !pending) {
            return Err(e.clone());
        }
        let mut shape = self.shapes.json(id);
        shape["save_status"] = json!(if pending { "pending" } else { "ready" });
        Ok(ToolResult::json(&shape))
    }

    pub(crate) fn tool_save_to_library(&mut self, args: &Value) -> Result<ToolResult, String> {
        let objects = self.resolve_many(args.get("objects"))?;
        let name = args.get("name").and_then(Value::as_str);
        if let Some(name) = name {
            self.shapes.name_for(name, None)?;
        }
        let folder = folder_typed(args.get("folder").and_then(Value::as_str).unwrap_or(""));
        let key = self.keep_in_library(&objects, name, &folder).map_err(|e| format!("{e:#}"))?;
        self.library_kept(key)
    }

    pub(crate) fn tool_edit_library(&mut self, args: &Value) -> Result<ToolResult, String> {
        let id = self.shapes.mine_named(args.get("shape"))?;
        let text = |k: &str| args.get(k).and_then(Value::as_str);
        if text("name").is_none() && text("folder").is_none() {
            return Err("give a name or a folder".into());
        }
        if let Some(name) = text("name") {
            self.shapes.name_for(name, Some(id))?;
            self.shapes.rename(id, name);
        }
        if let Some(folder) = text("folder") {
            self.shapes.move_to(id, folder_typed(folder));
        }
        self.library_kept(Key::Mine(id))
    }
}
