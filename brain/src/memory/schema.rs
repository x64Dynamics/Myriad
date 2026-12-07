use anyhow::Result;
use rusqlite::Connection;

pub fn init_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS zones (
            name TEXT PRIMARY KEY,
            kind TEXT NOT NULL,
            dimension TEXT NOT NULL,
            min_x INTEGER NOT NULL, min_y INTEGER NOT NULL, min_z INTEGER NOT NULL,
            max_x INTEGER NOT NULL, max_y INTEGER NOT NULL, max_z INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS storage_index (
            container_id TEXT NOT NULL,
            container_kind TEXT NOT NULL,
            dimension TEXT NOT NULL,
            x INTEGER NOT NULL, y INTEGER NOT NULL, z INTEGER NOT NULL,
            label TEXT NOT NULL,
            item_id TEXT NOT NULL,
            count INTEGER NOT NULL,
            category TEXT NOT NULL,
            mod_id TEXT NOT NULL,
            updated_at_ms INTEGER NOT NULL,
            PRIMARY KEY (container_id, item_id)
        );
        CREATE TABLE IF NOT EXISTS stock_rules (
            item_id TEXT PRIMARY KEY,
            target_qty INTEGER NOT NULL,
            priority INTEGER NOT NULL,
            is_player_kit INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS probed_machines (
            block_id TEXT PRIMARY KEY,
            schema_json TEXT NOT NULL,
            updated_at_ms INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS death_beacons (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            bot_name TEXT NOT NULL,
            dimension TEXT NOT NULL,
            x INTEGER NOT NULL, y INTEGER NOT NULL, z INTEGER NOT NULL,
            cause TEXT NOT NULL,
            died_at_ms INTEGER NOT NULL,
            recovered INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS audit_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            actor TEXT NOT NULL,
            event_type TEXT NOT NULL,
            detail TEXT NOT NULL,
            created_at_ms INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS nlu_traces (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            raw_text TEXT NOT NULL,
            intent_json TEXT NOT NULL,
            target_bot TEXT,
            confidence REAL NOT NULL,
            created_at_ms INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS htn_plans (
            plan_id TEXT PRIMARY KEY,
            contract_id TEXT NOT NULL,
            bot_name TEXT NOT NULL,
            plan_json TEXT NOT NULL,
            status TEXT NOT NULL,
            updated_at_ms INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS pending_approvals (
            approval_id TEXT PRIMARY KEY,
            requester TEXT NOT NULL,
            action_summary TEXT NOT NULL,
            item_id TEXT NOT NULL,
            qty INTEGER NOT NULL,
            contract_json TEXT NOT NULL,
            status TEXT NOT NULL,
            created_at_ms INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS player_observations (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            player_name TEXT NOT NULL,
            dimension TEXT NOT NULL,
            x INTEGER NOT NULL, y INTEGER NOT NULL, z INTEGER NOT NULL,
            kind TEXT NOT NULL,
            detail TEXT NOT NULL,
            observed_at_ms INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS learned_trails (
            dimension TEXT NOT NULL,
            x INTEGER NOT NULL, y INTEGER NOT NULL, z INTEGER NOT NULL,
            traversals INTEGER NOT NULL,
            updated_at_ms INTEGER NOT NULL,
            PRIMARY KEY (dimension, x, y, z)
        );
        CREATE TABLE IF NOT EXISTS failure_episodes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            bot_name TEXT NOT NULL,
            dimension TEXT NOT NULL,
            x INTEGER NOT NULL, y INTEGER NOT NULL, z INTEGER NOT NULL,
            action_kind TEXT NOT NULL,
            target_desc TEXT NOT NULL,
            reason TEXT NOT NULL,
            penalty REAL NOT NULL,
            occurred_at_ms INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS learned_macros (
            macro_key TEXT PRIMARY KEY,
            trigger_context TEXT NOT NULL,
            sequence_json TEXT NOT NULL,
            support_count INTEGER NOT NULL,
            updated_at_ms INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS modpack_recipes (
            recipe_id TEXT PRIMARY KEY,
            machine_type TEXT NOT NULL,
            recipe_json TEXT NOT NULL,
            updated_at_ms INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS modpack_catalog (
            item_id TEXT PRIMARY KEY,
            display_name TEXT NOT NULL,
            mod_id TEXT NOT NULL,
            updated_at_ms INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS neural_weights (
            model_name TEXT PRIMARY KEY,
            weights_json TEXT NOT NULL,
            updated_at_ms INTEGER NOT NULL
        );
        ",
    )?;
    Ok(())
}
