//! `lackey hook post-tool-use|stop`: a hook of the agent's. It reads the hook's JSON on its
//! input (the tool just called, with its input and result; the task is in the environment),
//! hands it to the server with the request for the person's edits, and prints what the agent
//! should be told. It always exits 0, so a hook never stops the agent.

use std::io::{Read, Write};

use anyhow::Result;
use sorcerer_core::ports::env::Env;

use crate::adapters::helper_way::HelperWay;
use crate::adapters::hooks::hook_output;

pub(super) fn hook(event: &str, env: &dyn Env, out: &mut dyn Write) -> Result<i32> {
    if let Some(way) = HelperWay::from_env(env) {
        // only an agent's hook has an input that ends, so it is read only once the way back says
        // an agent runs this
        let mut input = String::new();
        let _ = std::io::stdin().read_to_string(&mut input);
        let input = serde_json::from_str(&input).unwrap_or_default();
        let output = hook_output(event, &input, &way);
        if !output.is_empty() {
            writeln!(out, "{output}")?;
        }
    }
    Ok(0)
}
