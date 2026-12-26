use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::time::Instant;

use configuration::configuration::Config;

use crate::server::boot::{NpcLoader, NpcLoaderTrait};
use crate::server::model::warp::Warp;
use file_paths::script;

static PARALLEL_EXECUTIONS: usize = 100; // TODO add a conf for this

pub struct WarpLoader;
impl NpcLoaderTrait<Warp> for WarpLoader {
    fn parse_npc(file: &File, _config: &'static Config) -> Result<Vec<Warp>, String> {
        let reader = BufReader::new(file);
        let mut warps = Vec::<Warp>::new();
        for line in reader.lines() {
            let Ok(line) = line else {
                break;
            };
            match parse_warp_line(&line) {
                Ok(Some(warp)) => warps.push(warp),
                Ok(None) => {}
                Err(reason) => warn!("Warp line skipped: {reason}"),
            }
        }
        Ok(warps)
    }
}

fn parse_coordinate(line: &str, field: &str) -> Result<u16, String> {
    field.parse::<u16>().map_err(|e| format!("{line}: {field:?}: {e}"))
}

pub(crate) fn parse_warp_line(line: &str) -> Result<Option<Warp>, String> {
    if line.starts_with("//") || !line.contains("\twarp\t") {
        return Ok(None);
    }
    // A warp "boot" definition is as below
    // anthell01,253,32,0	warp	ant01	2,1,anthell02,34,263
    let line_fragment = line.split('\t').collect::<Vec<&str>>();
    if line_fragment.len() < 4 {
        return Err(format!("{line}: expected 4 tab separated fields"));
    }
    let source = line_fragment[0].split(',').collect::<Vec<&str>>();
    let destination = line_fragment[3].split(',').collect::<Vec<&str>>();
    if source.len() < 3 || destination.len() < 5 {
        return Err(format!("{line}: missing source or destination field"));
    }
    let mut warp = Warp::new();
    warp.set_name(line_fragment[2].to_string());
    warp.set_map_name(source[0].to_string());
    warp.set_x(parse_coordinate(line, source[1])?);
    warp.set_y(parse_coordinate(line, source[2])?);
    warp.set_x_size(parse_coordinate(line, destination[0])?);
    warp.set_y_size(parse_coordinate(line, destination[1])?);
    warp.set_dest_map_name(destination[2].to_string());
    warp.set_to_x(parse_coordinate(line, destination[3])?);
    warp.set_to_y(parse_coordinate(line, destination[4])?);
    Ok(Some(warp))
}

impl WarpLoader {
    pub async fn load_warps(config: &'static Config) -> HashMap<String, Vec<Warp>> {
        let start = Instant::now();
        let npc_loader = NpcLoader {
            conf_file: File::open(Path::new(script::NPC_DIR).join(script::WARPS_CONF)).unwrap(),
            root_path: script::NPC_DIR.to_string(),
            parallel_execution: PARALLEL_EXECUTIONS,
        };
        let warps = npc_loader.load_npc::<Warp, WarpLoader>(config).await;
        info!(
            "load {} warps in {}ms",
            warps.iter().fold(0, |memo, curr| memo + curr.1.len()),
            start.elapsed().as_millis()
        );
        warps
    }
}
