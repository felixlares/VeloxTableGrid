use sqlx::mysql::MySqlPoolOptions;
use std::fmt::Write as _;
use std::time::Instant;

const BATCH_SIZE: usize = 5_000;

fn load_dotenv() {
    let Ok(mut dir) = std::env::current_dir() else {
        return;
    };
    let env_path = loop {
        let candidate = dir.join(".env");
        if candidate.is_file() {
            break candidate;
        }
        if !dir.pop() {
            return;
        }
    };
    let Ok(content) = std::fs::read_to_string(&env_path) else {
        return;
    };
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map(str::trim).unwrap_or(line);
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        if key.is_empty() || std::env::var_os(key).is_some() {
            continue;
        }
        let mut val = v.trim();
        if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
            || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
        {
            val = &val[1..val.len() - 1];
        }
        std::env::set_var(key, val);
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    load_dotenv();
    let db_url = std::env::var("DATABASE_URL")
        .expect("Set DATABASE_URL, e.g. mysql://root:@127.0.0.1:3306/test-3kk-items");
    let total_rows: usize = std::env::var("VTG_SEED_ROWS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3_000_000);

    println!("Connecting to MySQL: {}", db_url);
    let pool = MySqlPoolOptions::new()
        .max_connections(4)
        .connect(&db_url)
        .await?;

    println!("Creating RPG Adventurer Guild tables...");
    for stmt in [
        "SET FOREIGN_KEY_CHECKS = 0",
        "DROP TABLE IF EXISTS guild_quests",
        "DROP TABLE IF EXISTS kingdoms",
        "DROP TABLE IF EXISTS adventurers",
        "DROP TABLE IF EXISTS guild_masters",
        "DROP TABLE IF EXISTS quest_issuers",
        "DROP TABLE IF EXISTS quest_ranks",
        "DROP TABLE IF EXISTS quest_statuses",
        "CREATE TABLE kingdoms (
            id INT PRIMARY KEY,
            name VARCHAR(120) NOT NULL
        ) ENGINE=InnoDB",
        "CREATE TABLE adventurers (
            id INT PRIMARY KEY,
            full_name VARCHAR(120) NOT NULL
        ) ENGINE=InnoDB",
        "CREATE TABLE guild_masters (
            id INT PRIMARY KEY,
            full_name VARCHAR(120) NOT NULL
        ) ENGINE=InnoDB",
        "CREATE TABLE quest_issuers (
            id INT PRIMARY KEY,
            full_name VARCHAR(120) NOT NULL
        ) ENGINE=InnoDB",
        "CREATE TABLE quest_ranks (
            id TINYINT PRIMARY KEY,
            code VARCHAR(10) NOT NULL
        ) ENGINE=InnoDB",
        "CREATE TABLE quest_statuses (
            id TINYINT PRIMARY KEY,
            code VARCHAR(12) NOT NULL
        ) ENGINE=InnoDB",
        "CREATE TABLE guild_quests (
            id BIGINT PRIMARY KEY,
            kingdom_id INT NOT NULL,
            adventurer_id INT NOT NULL,
            guild_master_id INT NOT NULL,
            issuer_id INT NOT NULL,
            rank_id TINYINT NOT NULL,
            status_id TINYINT NOT NULL,
            posted_on DATE NOT NULL,
            expires_on DATE NOT NULL,
            posted_year SMALLINT NOT NULL,
            quest_code VARCHAR(32) NOT NULL,
            party_size INT NOT NULL,
            supply_cost DOUBLE NOT NULL,
            gold_bounty DOUBLE NOT NULL,
            net_gold DOUBLE NOT NULL,
            roi_pct DOUBLE NOT NULL,
            realm VARCHAR(12) NOT NULL,
            archived_at DATETIME NULL
        ) ENGINE=InnoDB",
    ] {
        sqlx::query(stmt).execute(&pool).await?;
    }

    let kingdoms = [
        "Aurelia Citadel",
        "Ironspire Dominion",
        "Crimson Vale",
        "Mistwood Sanctuary",
        "Frostpeak Keep",
        "Dawnbreak Empire",
        "Solaris Republic",
        "Obsidian Bastion",
        "Stormwatch Isles",
        "Emerald Spire",
        "Valenhold Kingdom",
        "Silvercrest Duchy",
        "Drakemoor Clan",
        "Sunforge Guild",
        "Starfall Sanctum",
        "Shadowfen Order",
        "Highwind Enclave",
        "Thornwall Crown",
        "Moonshadow Court",
        "Ashen Throne",
    ];
    for (i, name) in kingdoms.iter().enumerate() {
        sqlx::query("INSERT INTO kingdoms (id, name) VALUES (?, ?)")
            .bind((i + 1) as i32)
            .bind(*name)
            .execute(&pool)
            .await?;
    }

    let adventurers = [
        "Kaito Takahashi",
        "Lyra Ashford",
        "Renji Sato",
        "Freya Lindholm",
        "Sora Watanabe",
        "Dante Vance",
        "Aria Sterling",
        "Kenji Morimoto",
        "Mira Solis",
        "Leonhardt Falk",
        "Yuna Hasegawa",
        "Cedric Thorne",
    ];
    for (i, name) in adventurers.iter().enumerate() {
        sqlx::query("INSERT INTO adventurers (id, full_name) VALUES (?, ?)")
            .bind((i + 1) as i32)
            .bind(*name)
            .execute(&pool)
            .await?;
    }

    let guild_masters = [
        "Aldric Vance",
        "Selene Kuroda",
        "Viktor Draken",
        "Elara Voss",
        "Gideon Mercer",
        "Haruka Shimizu",
        "Rowan Blackwood",
        "Isolde Sterling",
    ];
    for (i, name) in guild_masters.iter().enumerate() {
        sqlx::query("INSERT INTO guild_masters (id, full_name) VALUES (?, ?)")
            .bind((i + 1) as i32)
            .bind(*name)
            .execute(&pool)
            .await?;
    }

    let issuers = [
        "Royal Herald",
        "Guild Board",
        "Arcane Council",
        "Merchant Envoy",
        "Border Watch",
        "High Chronicler",
    ];
    for (i, name) in issuers.iter().enumerate() {
        sqlx::query("INSERT INTO quest_issuers (id, full_name) VALUES (?, ?)")
            .bind((i + 1) as i32)
            .bind(*name)
            .execute(&pool)
            .await?;
    }

    for (i, code) in ["S", "A", "B", "C"].iter().enumerate() {
        sqlx::query("INSERT INTO quest_ranks (id, code) VALUES (?, ?)")
            .bind((i + 1) as i8)
            .bind(*code)
            .execute(&pool)
            .await?;
    }

    for (i, code) in ["OPEN", "CLEARED", "FAILED", "EXPIRED"].iter().enumerate() {
        sqlx::query("INSERT INTO quest_statuses (id, code) VALUES (?, ?)")
            .bind((i + 1) as i8)
            .bind(*code)
            .execute(&pool)
            .await?;
    }

    let realms = ["NORTH", "EAST", "WEST", "SOUTH", "ABYSS"];

    println!(
        "Inserting {} rows into guild_quests in batches of {}...",
        total_rows, BATCH_SIZE
    );
    let t0 = Instant::now();
    let mut seed: u64 = 0x5EED_CAFE_BABE_1234;
    let next_rand = |s: &mut u64| -> u64 {
        let mut x = *s;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *s = x;
        x
    };

    let mut sql_buf = String::with_capacity(BATCH_SIZE * 135);
    let mut inserted = 0usize;

    while inserted < total_rows {
        let batch_end = (inserted + BATCH_SIZE).min(total_rows);
        sql_buf.clear();
        sql_buf.push_str(
            "INSERT INTO guild_quests (id, kingdom_id, adventurer_id, guild_master_id, issuer_id, rank_id, status_id, posted_on, expires_on, posted_year, quest_code, party_size, supply_cost, gold_bounty, net_gold, roi_pct, realm, archived_at) VALUES ",
        );

        for i in inserted..batch_end {
            if i > inserted {
                sql_buf.push(',');
            }
            let r1 = next_rand(&mut seed);
            let r2 = next_rand(&mut seed);

            let id = (i + 1) as u64;
            let k_id = 1 + (r1 % kingdoms.len() as u64);
            let adv_id = 1 + ((r1 >> 8) % adventurers.len() as u64);
            let gm_id = 1 + ((r1 >> 16) % guild_masters.len() as u64);
            let iss_id = 1 + ((r1 >> 24) % issuers.len() as u64);
            let rank_id = 1 + ((r2 >> 34) % 4);
            let st_id = 1 + ((r2 >> 38) % 4);
            let realm = realms[((r2 >> 42) % 5) as usize];

            let year = 2021 + ((r1 >> 32) % 6);
            let month = 1 + ((r1 >> 40) % 12);
            let day = 1 + ((r1 >> 48) % 28);
            let e_month = if month == 12 { 1 } else { month + 1 };
            let e_year = if month == 12 { year + 1 } else { year };

            let party = 1 + (r2 % 12);
            let unit_supply = 120.0 + ((r2 >> 10) % 4500) as f64;
            let mult = 1.15 + ((r2 >> 24) % 65) as f64 / 100.0;
            let cost = (party as f64 * unit_supply * 100.0).round() / 100.0;
            let bounty = (cost * mult * 100.0).round() / 100.0;
            let net = ((bounty - cost) * 100.0).round() / 100.0;
            let roi = if bounty > 0.0 {
                ((net / bounty) * 1000.0).round() / 10.0
            } else {
                0.0
            };

            let _ = write!(
                sql_buf,
                "({id},{k_id},{adv_id},{gm_id},{iss_id},{rank_id},{st_id},'{year:04}-{month:02}-{day:02}','{e_year:04}-{e_month:02}-{day:02}',{year},'QST-{q_num:07}',{party},{cost:.2},{bounty:.2},{net:.2},{roi:.1},'{realm}',NULL)",
                q_num = 100_000 + i
            );
        }

        sqlx::query(&sql_buf).execute(&pool).await?;
        inserted = batch_end;

        if inserted % 100_000 == 0 || inserted == total_rows {
            let secs = t0.elapsed().as_secs_f64();
            let rate = inserted as f64 / secs.max(0.001);
            println!(
                "Inserted {:>9} / {} quests ({:.1}s | {:.0} rows/s)",
                inserted, total_rows, secs, rate
            );
        }
    }

    println!("Creating composite indexes for millisecond queries...");
    let t_idx = Instant::now();
    for idx_sql in [
        "CREATE INDEX idx_gq_main ON guild_quests (archived_at, id DESC)",
        "CREATE INDEX idx_gq_filters ON guild_quests (archived_at, status_id, realm, posted_year, id DESC)",
        "CREATE INDEX idx_gq_kingdom ON guild_quests (archived_at, kingdom_id, id DESC)",
        "CREATE INDEX idx_gq_bounty ON guild_quests (archived_at, gold_bounty, id DESC)",
        "CREATE INDEX idx_gq_rank ON guild_quests (archived_at, rank_id, id DESC)",
        "CREATE INDEX idx_gq_posted ON guild_quests (archived_at, posted_on, id DESC)",
        "CREATE INDEX idx_gq_code ON guild_quests (quest_code)",
        "SET FOREIGN_KEY_CHECKS = 1",
    ] {
        sqlx::query(idx_sql).execute(&pool).await?;
    }
    println!(
        "Indexes built in {:.2}s! Total elapsed: {:.2}s.",
        t_idx.elapsed().as_secs_f64(),
        t0.elapsed().as_secs_f64()
    );
    println!("Done! Start veloxtablegrid-server with examples/configs/mysql-quests.example.json.");
    Ok(())
}
