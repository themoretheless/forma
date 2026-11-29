use crate::protocol::{self, CatalogEntry};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

pub const SEARCH_TOOL_NAME: &str = "search";
pub const EXECUTE_TOOL_NAME: &str = "execute";

pub const MAX_TOP_LEVEL_STEPS: usize = 64;
pub const MAX_TOTAL_EXECUTIONS: usize = 256;
pub const MAX_NESTING_DEPTH: usize = 8;

const DEFAULT_SEARCH_LIMIT: usize = 20;

pub fn search_tools(arguments: Option<&Value>) -> Result<Value, String> {
    let empty = Map::new();
    let args = match arguments {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(obj)) => obj,
        Some(_) => return Err("search arguments must be an object".into()),
    };

    for key in args.keys() {
        if !matches!(
            key.as_str(),
            "query"
                | "name"
                | "names"
                | "domain"
                | "target"
                | "readOnly"
                | "includeSchema"
                | "limit"
        ) {
            return Err(format!("Unknown search argument: {key}"));
        }
    }

    let query = optional_string(args, "query")?;
    let exact_name = optional_string(args, "name")?;
    let names = optional_string_list(args, "names")?;
    let domain = optional_enum(args, "domain", &["project", "design", "runtime", "ui"])?;
    let target = optional_enum(args, "target", &["studio", "embedded"])?;
    let read_only = optional_bool(args, "readOnly")?;
    let include_schema = optional_bool(args, "includeSchema")?.unwrap_or(true);
    let explicit_limit = optional_positive_usize(args, "limit")?;

    let has_exact_filter = exact_name.is_some() || names.is_some();
    let limit = explicit_limit.unwrap_or(if has_exact_filter {
        usize::MAX
    } else {
        DEFAULT_SEARCH_LIMIT
    });

    let tokens: Vec<String> = query
        .unwrap_or("")
        .split_whitespace()
        .map(|token| token.to_ascii_lowercase())
        .collect();
    let lower_query = query.unwrap_or("").trim().to_ascii_lowercase();

    let catalog = protocol::all_catalog_entries();
    let mut matched: Vec<(u8, &'static CatalogEntry)> = Vec::new();

    for entry in catalog {
        if let Some(d) = domain
            && entry.domain != d
        {
            continue;
        }
        if let Some(t) = target
            && entry.target != t
        {
            continue;
        }
        if let Some(ro) = read_only
            && entry.read_only != ro
        {
            continue;
        }
        if let Some(n) = exact_name
            && entry.name != n
        {
            continue;
        }
        if let Some(ref wanted) = names
            && !wanted.iter().any(|item| item == &entry.name)
        {
            continue;
        }
        if !tokens.is_empty() && !entry_matches_tokens(entry, &tokens) {
            continue;
        }
        let rank = rank_entry(entry, &lower_query, exact_name);
        matched.push((rank, entry));
    }

    matched.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));

    let total_matches = matched.len();
    let tools_json: Vec<Value> = matched
        .into_iter()
        .take(limit)
        .map(|(_, entry)| format_catalog_entry(entry, include_schema))
        .collect();
    let returned = tools_json.len();

    let mut out = Map::new();
    out.insert("totalCatalog".into(), json!(catalog.len()));
    out.insert("totalMatches".into(), json!(total_matches));
    out.insert("returned".into(), json!(returned));
    out.insert("tools".into(), Value::Array(tools_json));

    if let Some(wanted) = names {
        let missing: Vec<Value> = wanted
            .into_iter()
            .filter(|name| protocol::find_catalog_entry(name).is_none())
            .map(Value::String)
            .collect();
        if !missing.is_empty() {
            out.insert("missing".into(), Value::Array(missing));
        }
    }

    Ok(Value::Object(out))
}

fn optional_string<'a>(args: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(format!("Argument '{key}' must be a string")),
    }
}

fn optional_bool(args: &Map<String, Value>, key: &str) -> Result<Option<bool>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("Argument '{key}' must be a boolean")),
    }
}

fn optional_enum<'a>(
    args: &'a Map<String, Value>,
    key: &str,
    allowed: &[&str],
) -> Result<Option<&'a str>, String> {
    let Some(value) = optional_string(args, key)? else {
        return Ok(None);
    };
    if allowed.contains(&value) {
        Ok(Some(value))
    } else {
        Err(format!(
            "Invalid value '{value}' for '{key}' (expected {})",
            allowed.join(", ")
        ))
    }
}

fn optional_string_list(
    args: &Map<String, Value>,
    key: &str,
) -> Result<Option<Vec<String>>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let Some(s) = item.as_str() else {
                    return Err(format!("Argument '{key}' must be an array of strings"));
                };
                out.push(s.to_owned());
            }
            Ok(Some(out))
        }
        Some(_) => Err(format!("Argument '{key}' must be an array of strings")),
    }
}

fn optional_positive_usize(args: &Map<String, Value>, key: &str) -> Result<Option<usize>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => {
            let Some(v) = n.as_u64() else {
                return Err(format!("Argument '{key}' must be a positive integer"));
            };
            if v == 0 {
                return Err(format!("Argument '{key}' must be >= 1"));
            }
            usize::try_from(v)
                .map(Some)
                .map_err(|_| format!("Argument '{key}' is too large"))
        }
        Some(_) => Err(format!("Argument '{key}' must be a positive integer")),
    }
}

fn entry_matches_tokens(entry: &CatalogEntry, tokens: &[String]) -> bool {
    let mut prop_names = String::new();
    if let Some(props) = entry
        .input_schema
        .get("properties")
        .and_then(Value::as_object)
    {
        for prop in props.keys() {
            prop_names.push(' ');
            prop_names.push_str(&prop.to_ascii_lowercase());
        }
    }
    let haystack = format!(
        "{} {} {} {}{}",
        entry.name.to_ascii_lowercase(),
        entry.description.to_ascii_lowercase(),
        entry.domain.to_ascii_lowercase(),
        entry.target.to_ascii_lowercase(),
        prop_names
    );
    tokens.iter().all(|token| haystack.contains(token))
}

fn rank_entry(entry: &CatalogEntry, lower_query: &str, exact_name: Option<&str>) -> u8 {
    if exact_name.is_some_and(|n| entry.name == n) {
        return 0;
    }
    if lower_query.is_empty() {
        return 3;
    }
    let name_lower = entry.name.to_ascii_lowercase();
    if name_lower == lower_query {
        0
    } else if name_lower.starts_with(lower_query) {
        1
    } else if name_lower.contains(lower_query) {
        2
    } else {
        3
    }
}

fn format_catalog_entry(entry: &CatalogEntry, include_schema: bool) -> Value {
    let mut obj = Map::new();
    obj.insert("name".into(), json!(entry.name));
    obj.insert("domain".into(), json!(entry.domain));
    obj.insert("target".into(), json!(entry.target));
    obj.insert("readOnly".into(), json!(entry.read_only));
    obj.insert("destructive".into(), json!(entry.destructive));
    obj.insert("description".into(), json!(entry.description));
    obj.insert(
        "requiredArgs".into(),
        json!(protocol::required_arguments(entry)),
    );
    if include_schema {
        obj.insert("inputSchema".into(), entry.input_schema.clone());
    }
    Value::Object(obj)
}

pub trait PipelineHost {
    fn call_tool(&mut self, name: &str, args: Option<&Value>) -> Result<Value, String>;
    fn read_resource(&self, uri: &str) -> Result<Value, String>;
}

#[derive(Debug)]
struct PipelineEnv {
    vars: Map<String, Value>,
    last: Value,
    executions: usize,
    stop_on_error: bool,
    include_trace: bool,
    trace: Vec<Value>,
}

pub fn execute_pipeline<H: PipelineHost>(
    arguments: Option<&Value>,
    host: &mut H,
) -> Result<Value, String> {
    let Some(obj) = arguments.and_then(Value::as_object) else {
        return Err("execute arguments must be an object".into());
    };

    for key in obj.keys() {
        if !matches!(
            key.as_str(),
            "steps" | "vars" | "return" | "stopOnError" | "includeTrace"
        ) {
            return Err(format!("Unknown execute argument: {key}"));
        }
    }

    let Some(steps) = obj.get("steps").and_then(Value::as_array) else {
        return Err("execute requires a non-empty 'steps' array".into());
    };
    if steps.is_empty() {
        return Err("execute 'steps' array must not be empty".into());
    }
    if steps.len() > MAX_TOP_LEVEL_STEPS {
        return Err(format!(
            "execute 'steps' exceeds maximum of {MAX_TOP_LEVEL_STEPS} top-level steps"
        ));
    }

    let initial_vars = match obj.get("vars") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(vars)) => vars.clone(),
        Some(_) => return Err("execute 'vars' must be an object".into()),
    };

    let stop_on_error = optional_bool(obj, "stopOnError")?.unwrap_or(true);
    let include_trace = optional_bool(obj, "includeTrace")?.unwrap_or(false);

    let mut env = PipelineEnv {
        vars: initial_vars,
        last: Value::Null,
        executions: 0,
        stop_on_error,
        include_trace,
        trace: Vec::new(),
    };

    run_steps(steps, 0, &mut env, host)?;

    let final_result = match obj.get("return") {
        Some(ret_tmpl) => resolve_value(ret_tmpl, &env)?,
        None => env.last.clone(),
    };

    let mut out = Map::new();
    out.insert("result".into(), final_result);
    out.insert("stepsExecuted".into(), json!(env.executions));
    if env.include_trace {
        out.insert("trace".into(), Value::Array(env.trace));
    }
    Ok(Value::Object(out))
}

fn run_steps<H: PipelineHost>(
    steps: &[Value],
    depth: usize,
    env: &mut PipelineEnv,
    host: &mut H,
) -> Result<Value, String> {
    if depth >= MAX_NESTING_DEPTH {
        return Err(format!(
            "Pipeline nesting depth exceeded maximum of {MAX_NESTING_DEPTH}"
        ));
    }

    for (idx, step_val) in steps.iter().enumerate() {
        let Some(step) = step_val.as_object() else {
            return Err(format!("Step {idx} must be an object"));
        };
        let (kind, output) = match execute_single_step(step, depth, env, host) {
            Ok((kind, val)) => (kind, val),
            Err(err) => {
                if env.stop_on_error {
                    let kind = step_kind(step).unwrap_or("step");
                    return Err(format!("Step {idx} ({kind}) failed: {err}"));
                }
                let kind = step_kind(step).unwrap_or("step").to_owned();
                let err_val = json!({ "ok": false, "error": err });
                if let Some(binding) = step.get("as").and_then(Value::as_str)
                    && !binding.is_empty()
                {
                    env.vars.insert(binding.to_owned(), err_val.clone());
                }
                env.last = err_val;
                if env.include_trace {
                    env.trace.push(json!({
                        "index": idx,
                        "depth": depth,
                        "kind": kind,
                        "ok": false,
                        "error": err,
                    }));
                }
                continue;
            }
        };

        if let Some(as_val) = step.get("as") {
            let Some(binding) = as_val.as_str().filter(|s| !s.is_empty()) else {
                return Err(format!("Step {idx} 'as' must be a non-empty string"));
            };
            env.vars.insert(binding.to_owned(), output.clone());
        }
        env.last = output;
        if env.include_trace {
            let mut entry = json!({
                "index": idx,
                "depth": depth,
                "kind": kind,
                "ok": true,
            });
            if let Some(as_name) = step.get("as").and_then(Value::as_str) {
                entry["as"] = json!(as_name);
            }
            if let Some(tool_name) = step.get("tool").and_then(Value::as_str) {
                entry["tool"] = json!(tool_name);
            }
            env.trace.push(entry);
        }
    }

    Ok(env.last.clone())
}

fn step_kind(step: &Map<String, Value>) -> Option<&'static str> {
    if step.contains_key("tool") {
        Some("tool")
    } else if step.contains_key("resource") {
        Some("resource")
    } else if step.contains_key("set") {
        Some("set")
    } else if step.contains_key("op") {
        Some("op")
    } else if step.contains_key("if") {
        Some("if")
    } else if step.contains_key("for_each") {
        Some("for_each")
    } else if step.contains_key("assert") {
        Some("assert")
    } else {
        None
    }
}

fn bump_executions(env: &mut PipelineEnv) -> Result<(), String> {
    env.executions += 1;
    if env.executions > MAX_TOTAL_EXECUTIONS {
        return Err(format!(
            "Execution budget exceeded (max {MAX_TOTAL_EXECUTIONS} steps)"
        ));
    }
    Ok(())
}

fn execute_single_step<H: PipelineHost>(
    step: &Map<String, Value>,
    depth: usize,
    env: &mut PipelineEnv,
    host: &mut H,
) -> Result<(&'static str, Value), String> {
    bump_executions(env)?;

    let mut kind_count = 0usize;
    for k in ["tool", "resource", "set", "op", "if", "for_each", "assert"] {
        if step.contains_key(k) {
            kind_count += 1;
        }
    }
    if kind_count != 1 {
        return Err(
            "Step must contain exactly one of: tool, resource, set, op, if, for_each, assert"
                .into(),
        );
    }

    if let Some(tool_val) = step.get("tool") {
        let resolved_name = resolve_value(tool_val, env)?;
        let Some(name) = resolved_name.as_str() else {
            return Err("'tool' name must resolve to a string".into());
        };
        if name == EXECUTE_TOOL_NAME {
            return Err("Recursive calls to 'execute' inside a pipeline are not allowed".into());
        }
        let resolved_args = match step.get("args") {
            None | Some(Value::Null) => None,
            Some(args_tmpl) => {
                let val = resolve_value(args_tmpl, env)?;
                if !val.is_object() {
                    return Err("Tool 'args' must resolve to a JSON object".into());
                }
                Some(val)
            }
        };
        let result = if name == SEARCH_TOOL_NAME {
            search_tools(resolved_args.as_ref())?
        } else {
            host.call_tool(name, resolved_args.as_ref())?
        };
        return Ok(("tool", result));
    }

    if let Some(res_val) = step.get("resource") {
        let resolved_uri = resolve_value(res_val, env)?;
        let Some(uri) = resolved_uri.as_str() else {
            return Err("'resource' URI must resolve to a string".into());
        };
        let value = host.read_resource(uri)?;
        return Ok(("resource", value));
    }

    if let Some(var_val) = step.get("set") {
        let Some(var_name) = var_val.as_str().filter(|s| !s.is_empty()) else {
            return Err("'set' must be a non-empty variable name string".into());
        };
        let Some(val_tmpl) = step.get("value") else {
            return Err("'set' step requires a 'value' field".into());
        };
        let resolved = resolve_value(val_tmpl, env)?;
        env.vars.insert(var_name.to_owned(), resolved.clone());
        return Ok(("set", resolved));
    }

    if let Some(op_val) = step.get("op") {
        let Some(op_name) = op_val.as_str() else {
            return Err("'op' must be a string".into());
        };
        let result = execute_op(op_name, step, env)?;
        return Ok(("op", result));
    }

    if let Some(cond_val) = step.get("if") {
        let Some(then_steps) = step.get("then").and_then(Value::as_array) else {
            return Err("'if' step requires a 'then' array of steps".into());
        };
        let branch = if eval_condition(cond_val, &env.last, env)? {
            then_steps.as_slice()
        } else if let Some(else_val) = step.get("else") {
            let Some(else_steps) = else_val.as_array() else {
                return Err("'if' step 'else' must be an array of steps".into());
            };
            else_steps.as_slice()
        } else {
            return Ok(("if", env.last.clone()));
        };
        let result = run_steps(branch, depth + 1, env, host)?;
        return Ok(("if", result));
    }

    if let Some(iter_tmpl) = step.get("for_each") {
        let Some(body_steps) = step.get("steps").and_then(Value::as_array) else {
            return Err("'for_each' step requires a 'steps' array".into());
        };
        let item_var = step
            .get("item")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("item");
        let index_var = step
            .get("index")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("index");

        let resolved_items = resolve_value(iter_tmpl, env)?;
        let Some(items) = resolved_items.as_array() else {
            return Err("'for_each' target must resolve to a JSON array".into());
        };

        let prev_item = env.vars.get(item_var).cloned();
        let prev_index = env.vars.get(index_var).cloned();

        let mut results = Vec::with_capacity(items.len());
        let loop_res = (|| -> Result<(), String> {
            for (idx, item) in items.iter().enumerate() {
                env.vars.insert(item_var.to_owned(), item.clone());
                env.vars.insert(index_var.to_owned(), json!(idx));
                env.last = item.clone();
                let iter_out = run_steps(body_steps, depth + 1, env, host)?;
                results.push(iter_out);
            }
            Ok(())
        })();

        restore_var(&mut env.vars, item_var, prev_item);
        restore_var(&mut env.vars, index_var, prev_index);
        loop_res?;
        return Ok(("for_each", Value::Array(results)));
    }

    if let Some(cond_val) = step.get("assert") {
        if eval_condition(cond_val, &env.last, env)? {
            return Ok(("assert", json!(true)));
        }
        let message = match step.get("message") {
            Some(msg_tmpl) => {
                let resolved = resolve_value(msg_tmpl, env)?;
                value_to_display_string(&resolved)
            }
            None => "Pipeline assertion failed".to_owned(),
        };
        return Err(message);
    }

    Err("Invalid pipeline step".into())
}

fn restore_var(vars: &mut Map<String, Value>, name: &str, prev: Option<Value>) {
    match prev {
        Some(value) => {
            vars.insert(name.to_owned(), value);
        }
        None => {
            vars.remove(name);
        }
    }
}

fn execute_op(
    op_name: &str,
    step: &Map<String, Value>,
    env: &PipelineEnv,
) -> Result<Value, String> {
    let input = match step.get("input") {
        Some(tmpl) => resolve_value(tmpl, env)?,
        None => env.last.clone(),
    };

    match op_name {
        "get" => {
            let Some(path) = step.get("path").and_then(Value::as_str) else {
                return Err("op 'get' requires a 'path' string".into());
            };
            Ok(navigate_path(&input, path).cloned().unwrap_or(Value::Null))
        }
        "len" => match &input {
            Value::Array(items) => Ok(json!(items.len())),
            Value::Object(map) => Ok(json!(map.len())),
            Value::String(s) => Ok(json!(s.chars().count())),
            Value::Null => Ok(json!(0)),
            _ => Err("op 'len' expects array, object, string, or null".into()),
        },
        "keys" => match &input {
            Value::Object(map) => Ok(Value::Array(
                map.keys().map(|k| Value::String(k.clone())).collect(),
            )),
            _ => Err("op 'keys' expects an object".into()),
        },
        "values" => match &input {
            Value::Object(map) => Ok(Value::Array(map.values().cloned().collect())),
            _ => Err("op 'values' expects an object".into()),
        },
        "pick" | "omit" => {
            let fields = required_fields_list(step, op_name)?;
            let is_pick = op_name == "pick";
            match &input {
                Value::Object(map) => {
                    Ok(Value::Object(filter_object_fields(map, &fields, is_pick)))
                }
                Value::Array(items) => {
                    let mut out = Vec::with_capacity(items.len());
                    for item in items {
                        let Some(map) = item.as_object() else {
                            return Err(format!("op '{op_name}' array elements must be objects"));
                        };
                        out.push(Value::Object(filter_object_fields(map, &fields, is_pick)));
                    }
                    Ok(Value::Array(out))
                }
                _ => Err(format!(
                    "op '{op_name}' expects an object or array of objects"
                )),
            }
        }
        "filter" => {
            let Some(items) = input.as_array() else {
                return Err("op 'filter' expects an array input".into());
            };
            let Some(cond) = step.get("where") else {
                return Err("op 'filter' requires a 'where' condition".into());
            };
            let mut out = Vec::new();
            let mut sub_env = PipelineEnv {
                vars: env.vars.clone(),
                last: env.last.clone(),
                executions: env.executions,
                stop_on_error: env.stop_on_error,
                include_trace: false,
                trace: Vec::new(),
            };
            for (idx, item) in items.iter().enumerate() {
                sub_env.vars.insert("item".into(), item.clone());
                sub_env.vars.insert("index".into(), json!(idx));
                if eval_condition(cond, item, &sub_env)? {
                    out.push(item.clone());
                }
            }
            Ok(Value::Array(out))
        }
        "find" => {
            let Some(items) = input.as_array() else {
                return Err("op 'find' expects an array input".into());
            };
            let Some(cond) = step.get("where") else {
                return Err("op 'find' requires a 'where' condition".into());
            };
            let mut sub_env = PipelineEnv {
                vars: env.vars.clone(),
                last: env.last.clone(),
                executions: env.executions,
                stop_on_error: env.stop_on_error,
                include_trace: false,
                trace: Vec::new(),
            };
            for (idx, item) in items.iter().enumerate() {
                sub_env.vars.insert("item".into(), item.clone());
                sub_env.vars.insert("index".into(), json!(idx));
                if eval_condition(cond, item, &sub_env)? {
                    return Ok(item.clone());
                }
            }
            Ok(Value::Null)
        }
        "map" => {
            let Some(items) = input.as_array() else {
                return Err("op 'map' expects an array input".into());
            };
            let Some(select_tmpl) = step.get("select") else {
                return Err("op 'map' requires a 'select' template".into());
            };
            let mut out = Vec::with_capacity(items.len());
            let mut sub_env = PipelineEnv {
                vars: env.vars.clone(),
                last: env.last.clone(),
                executions: env.executions,
                stop_on_error: env.stop_on_error,
                include_trace: false,
                trace: Vec::new(),
            };
            for (idx, item) in items.iter().enumerate() {
                sub_env.vars.insert("item".into(), item.clone());
                sub_env.vars.insert("index".into(), json!(idx));
                sub_env.last = item.clone();
                out.push(resolve_value(select_tmpl, &sub_env)?);
            }
            Ok(Value::Array(out))
        }
        "slice" => {
            let start_idx = match step.get("start") {
                None | Some(Value::Null) => 0isize,
                Some(v) => resolve_value(v, env)?
                    .as_i64()
                    .and_then(|n| isize::try_from(n).ok())
                    .ok_or("op 'slice' 'start' must be an integer")?,
            };
            let end_opt = match step.get("end") {
                None | Some(Value::Null) => None,
                Some(v) => Some(
                    resolve_value(v, env)?
                        .as_i64()
                        .and_then(|n| isize::try_from(n).ok())
                        .ok_or("op 'slice' 'end' must be an integer")?,
                ),
            };
            match &input {
                Value::Array(items) => {
                    let (s, e) = normalize_slice_bounds(items.len(), start_idx, end_opt);
                    Ok(Value::Array(items[s..e].to_vec()))
                }
                Value::String(text) => {
                    let chars: Vec<char> = text.chars().collect();
                    let (s, e) = normalize_slice_bounds(chars.len(), start_idx, end_opt);
                    Ok(Value::String(chars[s..e].iter().collect()))
                }
                _ => Err("op 'slice' expects an array or string input".into()),
            }
        }
        "merge" => {
            let Some(mut base) = input.as_object().cloned() else {
                return Err("op 'merge' expects an object input".into());
            };
            let Some(with_tmpl) = step.get("with") else {
                return Err("op 'merge' requires a 'with' object".into());
            };
            let resolved_with = resolve_value(with_tmpl, env)?;
            let Some(extra) = resolved_with.as_object() else {
                return Err("op 'merge' 'with' must resolve to an object".into());
            };
            for (k, v) in extra {
                base.insert(k.clone(), v.clone());
            }
            Ok(Value::Object(base))
        }
        "replace" => {
            let Some(text) = input.as_str() else {
                return Err("op 'replace' expects a string input".into());
            };
            let Some(from_tmpl) = step.get("from") else {
                return Err("op 'replace' requires a 'from' string".into());
            };
            let Some(to_tmpl) = step.get("to") else {
                return Err("op 'replace' requires a 'to' string".into());
            };
            let from_val = resolve_value(from_tmpl, env)?;
            let to_val = resolve_value(to_tmpl, env)?;
            let (Some(from_s), Some(to_s)) = (from_val.as_str(), to_val.as_str()) else {
                return Err("op 'replace' 'from' and 'to' must resolve to strings".into());
            };
            Ok(Value::String(text.replace(from_s, to_s)))
        }
        "parse_json" => {
            let Some(text) = input.as_str() else {
                return Err("op 'parse_json' expects a string input".into());
            };
            serde_json::from_str(text).map_err(|e| format!("op 'parse_json' invalid JSON: {e}"))
        }
        "stringify_json" => serde_json::to_string(&input)
            .map(Value::String)
            .map_err(|e| e.to_string()),
        other => Err(format!("Unknown op '{other}'")),
    }
}

fn required_fields_list(
    step: &Map<String, Value>,
    op_name: &str,
) -> Result<BTreeSet<String>, String> {
    let Some(arr) = step.get("fields").and_then(Value::as_array) else {
        return Err(format!(
            "op '{op_name}' requires a 'fields' array of strings"
        ));
    };
    let mut fields = BTreeSet::new();
    for item in arr {
        let Some(name) = item.as_str() else {
            return Err(format!("op '{op_name}' 'fields' elements must be strings"));
        };
        fields.insert(name.to_owned());
    }
    Ok(fields)
}

fn filter_object_fields(
    map: &Map<String, Value>,
    fields: &BTreeSet<String>,
    keep: bool,
) -> Map<String, Value> {
    map.iter()
        .filter(|(k, _)| fields.contains(*k) == keep)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn normalize_slice_bounds(len: usize, start: isize, end: Option<isize>) -> (usize, usize) {
    let clamp_idx = |idx: isize| -> usize {
        let normalized = if idx < 0 { len as isize + idx } else { idx };
        normalized.clamp(0, len as isize) as usize
    };
    let s = clamp_idx(start);
    let e = end.map_or(len, clamp_idx);
    if e < s { (s, s) } else { (s, e) }
}

fn eval_condition(cond: &Value, subject: &Value, env: &PipelineEnv) -> Result<bool, String> {
    match cond {
        Value::Bool(b) => Ok(*b),
        Value::String(expr) => {
            if expr.starts_with('$') {
                let resolved = resolve_reference(expr, env)?;
                Ok(is_truthy(&resolved))
            } else {
                Ok(navigate_path(subject, expr).is_some_and(is_truthy))
            }
        }
        Value::Object(obj) => {
            if let Some(all) = obj.get("all") {
                let Some(arr) = all.as_array() else {
                    return Err("condition 'all' must be an array".into());
                };
                for sub in arr {
                    if !eval_condition(sub, subject, env)? {
                        return Ok(false);
                    }
                }
                return Ok(true);
            }
            if let Some(any) = obj.get("any") {
                let Some(arr) = any.as_array() else {
                    return Err("condition 'any' must be an array".into());
                };
                for sub in arr {
                    if eval_condition(sub, subject, env)? {
                        return Ok(true);
                    }
                }
                return Ok(false);
            }
            if let Some(not) = obj.get("not") {
                return Ok(!eval_condition(not, subject, env)?);
            }

            let target = if let Some(val_tmpl) = obj.get("value") {
                resolve_value(val_tmpl, env)?
            } else if let Some(path_str) = obj.get("path").and_then(Value::as_str) {
                resolve_condition_path(path_str, subject, env)?
            } else {
                subject.clone()
            };

            if let Some(expected_tmpl) = obj.get("eq") {
                let expected = resolve_value(expected_tmpl, env)?;
                return Ok(json_eq(&target, &expected));
            }
            if let Some(expected_tmpl) = obj.get("neq") {
                let expected = resolve_value(expected_tmpl, env)?;
                return Ok(!json_eq(&target, &expected));
            }
            if let Some(rhs_tmpl) = obj.get("gt") {
                return compare_numbers(&target, &resolve_value(rhs_tmpl, env)?, |a, b| a > b);
            }
            if let Some(rhs_tmpl) = obj.get("gte") {
                return compare_numbers(&target, &resolve_value(rhs_tmpl, env)?, |a, b| a >= b);
            }
            if let Some(rhs_tmpl) = obj.get("lt") {
                return compare_numbers(&target, &resolve_value(rhs_tmpl, env)?, |a, b| a < b);
            }
            if let Some(rhs_tmpl) = obj.get("lte") {
                return compare_numbers(&target, &resolve_value(rhs_tmpl, env)?, |a, b| a <= b);
            }
            if let Some(needle_tmpl) = obj.get("contains") {
                let needle = resolve_value(needle_tmpl, env)?;
                return match (&target, &needle) {
                    (Value::String(hay), Value::String(pat)) => Ok(hay.contains(pat.as_str())),
                    (Value::Array(items), val) => Ok(items.iter().any(|item| json_eq(item, val))),
                    (Value::Object(map), Value::String(key)) => Ok(map.contains_key(key)),
                    _ => Ok(false),
                };
            }
            if let Some(prefix_tmpl) = obj.get("startsWith") {
                let prefix = resolve_value(prefix_tmpl, env)?;
                return Ok(match (target.as_str(), prefix.as_str()) {
                    (Some(s), Some(p)) => s.starts_with(p),
                    _ => false,
                });
            }
            if let Some(suffix_tmpl) = obj.get("endsWith") {
                let suffix = resolve_value(suffix_tmpl, env)?;
                return Ok(match (target.as_str(), suffix.as_str()) {
                    (Some(s), Some(p)) => s.ends_with(p),
                    _ => false,
                });
            }
            if let Some(want_exists) = obj.get("exists").and_then(Value::as_bool) {
                let exists = !target.is_null();
                return Ok(exists == want_exists);
            }
            if let Some(want_truthy) = obj.get("truthy").and_then(Value::as_bool) {
                return Ok(is_truthy(&target) == want_truthy);
            }
            if obj.contains_key("path") || obj.contains_key("value") {
                return Ok(is_truthy(&target));
            }
            Err("Invalid condition object".into())
        }
        _ => Err("Condition must be a boolean, string reference/path, or object".into()),
    }
}

fn resolve_condition_path(path: &str, subject: &Value, env: &PipelineEnv) -> Result<Value, String> {
    if path.starts_with('$') {
        resolve_reference(path, env)
    } else {
        Ok(navigate_path(subject, path).cloned().unwrap_or(Value::Null))
    }
}

fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(na), Value::Number(nb)) => {
            if na == nb {
                true
            } else if let (Some(fa), Some(fb)) = (na.as_f64(), nb.as_f64()) {
                fa == fb
            } else {
                false
            }
        }
        _ => a == b,
    }
}

fn compare_numbers<F>(a: &Value, b: &Value, cmp: F) -> Result<bool, String>
where
    F: FnOnce(f64, f64) -> bool,
{
    let Some(fa) = a.as_f64() else {
        return Ok(false);
    };
    let Some(fb) = b.as_f64() else {
        return Ok(false);
    };
    Ok(cmp(fa, fb))
}

fn is_truthy(val: &Value) -> bool {
    match val {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(arr) => !arr.is_empty(),
        Value::Object(obj) => !obj.is_empty(),
    }
}

fn resolve_value(template: &Value, env: &PipelineEnv) -> Result<Value, String> {
    match template {
        Value::Null | Value::Bool(_) | Value::Number(_) => Ok(template.clone()),
        Value::String(s) => resolve_string(s, env),
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(resolve_value(item, env)?);
            }
            Ok(Value::Array(out))
        }
        Value::Object(obj) => {
            let mut out = Map::with_capacity(obj.len());
            for (k, v) in obj {
                out.insert(k.clone(), resolve_value(v, env)?);
            }
            Ok(Value::Object(out))
        }
    }
}

fn resolve_string(input: &str, env: &PipelineEnv) -> Result<Value, String> {
    if let Some(escaped) = input.strip_prefix("$$")
        && !input.contains("${")
    {
        return Ok(Value::String(format!("${escaped}")));
    }
    if input.starts_with('$') && !input.starts_with("${") && !input.contains("${") {
        return resolve_reference(input, env);
    }
    if !input.contains("${") {
        return Ok(Value::String(input.to_owned()));
    }

    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(dollar_idx) = rest.find('$') {
        out.push_str(&rest[..dollar_idx]);
        let after_dollar = &rest[dollar_idx..];
        if let Some(after_escaped) = after_dollar.strip_prefix("$${") {
            out.push_str("${");
            rest = after_escaped;
            continue;
        }
        if let Some(after_brace) = after_dollar.strip_prefix("${") {
            let Some(close_idx) = after_brace.find('}') else {
                return Err(format!("Unclosed interpolation in '{input}'"));
            };
            let expr = after_brace[..close_idx].trim();
            if expr.is_empty() {
                return Err(format!("Empty interpolation '${{}}' in '{input}'"));
            }
            let val = resolve_reference_body(expr, env)?;
            out.push_str(&value_to_display_string(&val));
            rest = &after_brace[close_idx + 1..];
        } else {
            out.push('$');
            rest = &after_dollar[1..];
        }
    }
    out.push_str(rest);
    Ok(Value::String(out))
}

fn value_to_display_string(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(_) | Value::Object(_) => serde_json::to_string(val).unwrap_or_default(),
    }
}

fn resolve_reference(expr: &str, env: &PipelineEnv) -> Result<Value, String> {
    let body = expr
        .strip_prefix('$')
        .ok_or_else(|| format!("Invalid variable reference '{expr}'"))?;
    resolve_reference_body(body, env)
}

fn resolve_reference_body(body: &str, env: &PipelineEnv) -> Result<Value, String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err("Empty variable reference '$'".into());
    }
    let split_idx = trimmed.find(['.', '[']).unwrap_or(trimmed.len());
    let root = &trimmed[..split_idx];
    let tail = &trimmed[split_idx..];

    let base_owned: Option<Value>;
    let base_ref: &Value = match root {
        "last" => &env.last,
        "vars" => {
            base_owned = Some(Value::Object(env.vars.clone()));
            base_owned.as_ref().unwrap_or(&Value::Null)
        }
        name => match env.vars.get(name) {
            Some(v) => v,
            None => return Ok(Value::Null),
        },
    };

    if tail.is_empty() {
        return Ok(base_ref.clone());
    }
    Ok(navigate_path(base_ref, tail)
        .cloned()
        .unwrap_or(Value::Null))
}

#[derive(Debug)]
enum PathSegment<'a> {
    Key(&'a str),
    Index(usize),
}

fn parse_path_segments(path: &str) -> Vec<PathSegment<'_>> {
    let mut segments = Vec::new();
    let mut i = 0;
    let bytes = path.as_bytes();
    while i < bytes.len() {
        match bytes[i] {
            b'.' => i += 1,
            b'[' => {
                i += 1;
                let start = i;
                while i < bytes.len() && bytes[i] != b']' {
                    i += 1;
                }
                let inner = path[start..i].trim();
                if i < bytes.len() && bytes[i] == b']' {
                    i += 1;
                }
                if let Ok(idx) = inner.parse::<usize>() {
                    segments.push(PathSegment::Index(idx));
                } else {
                    let unquoted = inner.trim_matches(|c| c == '"' || c == '\'');
                    segments.push(PathSegment::Key(unquoted));
                }
            }
            _ => {
                let start = i;
                while i < bytes.len() && bytes[i] != b'.' && bytes[i] != b'[' {
                    i += 1;
                }
                let token = &path[start..i];
                if let Ok(idx) = token.parse::<usize>() {
                    segments.push(PathSegment::Index(idx));
                } else if !token.is_empty() {
                    segments.push(PathSegment::Key(token));
                }
            }
        }
    }
    segments
}

fn navigate_path<'a>(mut current: &'a Value, path: &str) -> Option<&'a Value> {
    for segment in parse_path_segments(path) {
        current = match (current, segment) {
            (Value::Object(map), PathSegment::Key(key)) => map.get(key)?,
            (Value::Array(items), PathSegment::Index(idx)) => items.get(idx)?,
            _ => return None,
        };
    }
    Some(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_filters_by_query_domain_target_readonly_names_and_schema_flag() {
        let all = search_tools(Some(&json!({ "limit": 100 }))).unwrap();
        assert_eq!(all["totalCatalog"], 57);
        assert_eq!(all["totalMatches"], 57);
        assert_eq!(all["returned"], 57);

        let design_read = search_tools(Some(&json!({
            "domain": "design",
            "readOnly": true,
            "includeSchema": false,
            "limit": 5
        })))
        .unwrap();
        assert!(design_read["returned"].as_u64().unwrap() <= 5);
        for item in design_read["tools"].as_array().unwrap() {
            assert_eq!(item["domain"], "design");
            assert_eq!(item["readOnly"], true);
            assert!(item.get("inputSchema").is_none());
        }

        let by_query = search_tools(Some(&json!({
            "query": "snapshot",
            "target": "embedded"
        })))
        .unwrap();
        assert_eq!(by_query["tools"][0]["name"], "ui_render_snapshot");

        let exact = search_tools(Some(&json!({
            "names": ["file_read", "ui_click", "no_such_tool"]
        })))
        .unwrap();
        assert_eq!(exact["returned"], 2);
        assert_eq!(exact["missing"], json!(["no_such_tool"]));

        assert!(search_tools(Some(&json!({ "extra": true }))).is_err());
        assert!(search_tools(Some(&json!({ "limit": 0 }))).is_err());
    }

    struct MockHost {
        calls: Vec<(String, Value)>,
        fail_all: bool,
    }

    impl PipelineHost for MockHost {
        fn call_tool(&mut self, name: &str, args: Option<&Value>) -> Result<Value, String> {
            if self.fail_all {
                return Err(format!("boom in {name}"));
            }
            let args_val = args.cloned().unwrap_or_else(|| json!({}));
            self.calls.push((name.to_owned(), args_val.clone()));
            match name {
                "ide_status" => Ok(json!({
                    "entry": "ui/Demo.ui",
                    "mode": "design",
                    "controls": [
                        { "key": "first", "clicks": 0 },
                        { "key": "second", "clicks": 2 }
                    ]
                })),
                "file_read" => Ok(json!({
                    "path": args_val["path"],
                    "content": "Text { text: \"Old\" }"
                })),
                "ui_click" => Ok(json!({
                    "key": args_val["key"],
                    "clicksAfter": 1
                })),
                _ => Err(format!("unexpected tool {name}")),
            }
        }

        fn read_resource(&self, uri: &str) -> Result<Value, String> {
            match uri {
                "forma://ui/status" => Ok(json!({ "controlCount": 2 })),
                _ => Err(format!("missing resource {uri}")),
            }
        }
    }

    #[test]
    fn execute_chains_tools_variables_ops_and_control_flow() {
        let mut host = MockHost {
            calls: Vec::new(),
            fail_all: false,
        };

        let result = execute_pipeline(
            Some(&json!({
                "includeTrace": true,
                "vars": { "replacement": "New" },
                "steps": [
                    { "tool": "ide_status", "as": "status" },
                    { "tool": "file_read", "args": { "path": "$status.entry" }, "as": "file" },
                    { "op": "replace", "input": "$file.content", "from": "Old", "to": "$replacement", "as": "updated" },
                    { "op": "filter", "input": "$status.controls", "where": { "path": "clicks", "gt": 0 }, "as": "clicked_controls" },
                    { "op": "map", "input": "$clicked_controls", "select": { "k": "$item.key", "label": "btn-${item.key}" }, "as": "mapped" },
                    { "op": "find", "input": "$status.controls", "where": { "path": "key", "eq": "first" }, "as": "first_ctrl" },
                    { "op": "pick", "input": "$first_ctrl", "fields": ["key"], "as": "picked" },
                    { "op": "merge", "input": "$picked", "with": { "extra": true }, "as": "merged" },
                    { "if": { "path": "$first_ctrl.clicks", "eq": 0 }, "then": [
                        { "tool": "ui_click", "args": { "key": "$first_ctrl.key" }, "as": "click_res" }
                    ]},
                    { "for_each": ["first"], "item": "btn", "steps": [
                        { "set": "tag", "value": "clicked:${btn}:${index}" }
                    ], "as": "tags" },
                    { "resource": "forma://ui/status", "as": "res_status" },
                    { "op": "stringify_json", "input": "$res_status", "as": "json_text" },
                    { "op": "parse_json", "input": "$json_text", "as": "parsed" },
                    { "op": "len", "input": "$clicked_controls", "as": "active_len" },
                    { "op": "keys", "input": "$merged", "as": "merged_keys" },
                    { "op": "values", "input": "$picked", "as": "picked_values" },
                    { "op": "omit", "input": "$merged", "fields": ["extra"], "as": "omitted" },
                    { "op": "slice", "input": [10, 20, 30, 40], "start": 1, "end": 3, "as": "sliced" },
                    { "op": "get", "input": "$parsed", "path": "controlCount", "as": "cnt" },
                    { "assert": { "path": "$cnt", "eq": 2 }, "message": "expected 2 controls" }
                ],
                "return": {
                    "updated": "$updated",
                    "mapped": "$mapped",
                    "click": "$click_res.clicksAfter",
                    "tags": "$tags",
                    "activeLen": "$active_len",
                    "mergedKeys": "$merged_keys",
                    "pickedValues": "$picked_values",
                    "omitted": "$omitted",
                    "sliced": "$sliced"
                }
            })),
            &mut host,
        )
        .unwrap();

        assert_eq!(result["result"]["updated"], "Text { text: \"New\" }");
        assert_eq!(
            result["result"]["mapped"],
            json!([{ "k": "second", "label": "btn-second" }])
        );
        assert_eq!(result["result"]["click"], 1);
        assert_eq!(result["result"]["tags"], json!(["clicked:first:0"]));
        assert_eq!(result["result"]["activeLen"], 1);
        assert_eq!(result["result"]["pickedValues"], json!(["first"]));
        assert_eq!(result["result"]["omitted"], json!({ "key": "first" }));
        assert_eq!(result["result"]["sliced"], json!([20, 30]));
        assert!(result["trace"].as_array().unwrap().len() >= 20);
        assert_eq!(host.calls.len(), 3);
    }

    #[test]
    fn execute_respects_stop_on_error_recursion_guard_and_budget() {
        let mut host = MockHost {
            calls: Vec::new(),
            fail_all: true,
        };

        // Recursive execute is forbidden.
        let rec = execute_pipeline(
            Some(&json!({ "steps": [{ "tool": "execute" }] })),
            &mut host,
        );
        assert!(rec.unwrap_err().contains("Recursive calls"));

        // stopOnError = false records error object and proceeds.
        let cont = execute_pipeline(
            Some(&json!({
                "stopOnError": false,
                "includeTrace": true,
                "steps": [
                    { "tool": "ide_status", "as": "first" },
                    { "set": "second", "value": "recovered" }
                ],
                "return": { "first": "$first", "second": "$second" }
            })),
            &mut host,
        )
        .unwrap();
        assert_eq!(cont["result"]["first"]["ok"], false);
        assert_eq!(cont["result"]["second"], "recovered");
        assert_eq!(cont["trace"][0]["ok"], false);

        // Execution budget enforced across loops.
        let items: Vec<usize> = (0..300).collect();
        let budget = execute_pipeline(
            Some(&json!({
                "steps": [
                    { "for_each": items, "steps": [{ "set": "x", "value": "$item" }] }
                ]
            })),
            &mut host,
        );
        assert!(budget.unwrap_err().contains("Execution budget exceeded"));
    }
}
