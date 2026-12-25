use std::env;
use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use telostate::custodian::{
    AdvanceEpochRequest, BeginReworkRequest, ClosureJudgmentRequest, CommitGenerationRequest,
    CreateTriadRequest, Custodian, PatchWorkingRequest, RecordEvidenceRequest, RewindRequest,
    RollbackGenerationRequest, SyncActiveReworkPreconditionsRequest, TryCloseRequest,
};
use telostate::protocol::handle_line;
use telostate::store::Store;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(io::stderr(), "telostate: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        print_usage();
        return Ok(());
    };
    if matches!(cmd, "-h" | "--help" | "help") {
        print_usage();
        return Ok(());
    }

    let db_path = flag_value(&args, "--db").ok_or("missing required --db <sqlite-path>")?;
    let store = Store::open(db_path)?;
    let mut cust = Custodian::new(store);

    match cmd {
        "serve" => {
            let stdin = io::stdin();
            let mut stdout = io::stdout().lock();
            for line in stdin.lock().lines() {
                let line = line?;
                if line.trim().is_empty() {
                    continue;
                }
                let resp = handle_line(&mut cust, &line);
                serde_json::to_writer(&mut stdout, &resp)?;
                stdout.write_all(b"\n")?;
                stdout.flush()?;
            }
        }
        "create" => {
            let raw = flag_value(&args, "--json").ok_or("missing --json <CreateTriadRequest>")?;
            let req: CreateTriadRequest = serde_json::from_str(&raw)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&cust.create_triad(req)?)?
            );
        }
        "patch" => {
            let raw = flag_value(&args, "--json").ok_or("missing --json <PatchWorkingRequest>")?;
            let req: PatchWorkingRequest = serde_json::from_str(&raw)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&cust.patch_working(req)?)?
            );
        }
        "evidence" => {
            let raw =
                flag_value(&args, "--json").ok_or("missing --json <RecordEvidenceRequest>")?;
            let req: RecordEvidenceRequest = serde_json::from_str(&raw)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&cust.record_evidence(req)?)?
            );
        }
        "close" => {
            let raw = flag_value(&args, "--json").ok_or("missing --json <TryCloseRequest>")?;
            let req: TryCloseRequest = serde_json::from_str(&raw)?;
            println!("{}", serde_json::to_string_pretty(&cust.try_close(req)?)?);
        }
        "rewind" => {
            let raw = flag_value(&args, "--json").ok_or("missing --json <RewindRequest>")?;
            let req: RewindRequest = serde_json::from_str(&raw)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&cust.rewind_to_origin(req)?)?
            );
        }
        "advance-epoch" => {
            let raw = flag_value(&args, "--json").ok_or("missing --json <AdvanceEpochRequest>")?;
            let req: AdvanceEpochRequest = serde_json::from_str(&raw)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&cust.advance_epoch(req)?)?
            );
        }
        "commit-generation" => {
            let raw =
                flag_value(&args, "--json").ok_or("missing --json <CommitGenerationRequest>")?;
            let req: CommitGenerationRequest = serde_json::from_str(&raw)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&cust.commit_generation(req)?)?
            );
        }
        "rollback-generation" => {
            let raw =
                flag_value(&args, "--json").ok_or("missing --json <RollbackGenerationRequest>")?;
            let req: RollbackGenerationRequest = serde_json::from_str(&raw)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&cust.rollback_generation(req)?)?
            );
        }
        "begin-rework" => {
            let raw = flag_value(&args, "--json").ok_or("missing --json <BeginReworkRequest>")?;
            let req: BeginReworkRequest = serde_json::from_str(&raw)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&cust.begin_active_rework(req)?)?
            );
        }
        "sync-rework-preconditions" => {
            let raw = flag_value(&args, "--json")
                .ok_or("missing --json <SyncActiveReworkPreconditionsRequest>")?;
            let req: SyncActiveReworkPreconditionsRequest = serde_json::from_str(&raw)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&cust.sync_active_rework_preconditions(req)?)?
            );
        }
        "judge-closure" => {
            let raw =
                flag_value(&args, "--json").ok_or("missing --json <ClosureJudgmentRequest>")?;
            let req: ClosureJudgmentRequest = serde_json::from_str(&raw)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&cust.judge_goal_closure(req)?)?
            );
        }
        "snapshot" => {
            let id = flag_value(&args, "--id").ok_or("missing --id <telos_id>")?;
            println!(
                "{}",
                serde_json::to_string_pretty(&cust.export_observation_snapshot(&id)?)?
            );
        }
        "anchor" => {
            let id = flag_value(&args, "--id").ok_or("missing --id <telos_id>")?;
            println!(
                "{}",
                serde_json::to_string_pretty(&cust.export_anchor(&id)?)?
            );
        }
        other => return Err(format!("unknown subcommand: {other}").into()),
    }
    Ok(())
}

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn print_usage() {
    println!(
        "Usage: telostate <serve|create|patch|evidence|close|rewind|advance-epoch|commit-generation|rollback-generation|begin-rework|sync-rework-preconditions|judge-closure|snapshot|anchor> --db <sqlite-path> [--id <telos_id>] [--json <payload>]"
    );
}
