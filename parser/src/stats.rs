use futures_util::future::try_join;
use serde::Deserialize;
use worker::{D1Database, Result};

use crate::models::{PlatformBreakdown, StatsResponse};

const UPSERT_PING_SQL: &str = "INSERT INTO clients (id, platform, first_seen, last_seen) \
     VALUES (?1, ?2, ?3, ?3) \
     ON CONFLICT(id) DO UPDATE SET last_seen = excluded.last_seen, platform = excluded.platform";

const ACTIVE_STATS_SQL: &str = "SELECT \
     COALESCE(SUM(CASE WHEN last_seen = ?1 THEN 1 ELSE 0 END), 0) AS dau, \
     COUNT(*) AS wau, \
     COALESCE(SUM(CASE WHEN platform = 'android' THEN 1 ELSE 0 END), 0) AS wau_android, \
     COALESCE(SUM(CASE WHEN platform = 'ios' THEN 1 ELSE 0 END), 0) AS wau_ios \
     FROM clients \
     WHERE last_seen >= ?2";

const TOTAL_PLATFORMS_SQL: &str = "SELECT platform, COUNT(*) AS cnt FROM clients GROUP BY platform";

#[derive(Debug, Deserialize, Default)]
struct ActiveStatsRow {
    dau: u64,
    wau: u64,
    wau_android: u64,
    wau_ios: u64,
}

#[derive(Debug, Deserialize)]
struct PlatformCountRow {
    platform: String,
    cnt: u64,
}

pub async fn upsert_client_ping(
    db: &D1Database,
    id: &str,
    platform: &str,
    today: &str,
) -> Result<()> {
    let stmt = db.prepare(UPSERT_PING_SQL);
    let query = stmt.bind(&[id.into(), platform.into(), today.into()])?;
    query.run().await?;
    Ok(())
}

pub async fn query_stats(db: &D1Database, today: &str, week_start: &str) -> Result<StatsResponse> {
    let active_query = db
        .prepare(ACTIVE_STATS_SQL)
        .bind(&[today.into(), week_start.into()])?;
    let totals_query = db.prepare(TOTAL_PLATFORMS_SQL);

    let (active_opt, totals_res) = try_join(
        active_query.first::<ActiveStatsRow>(None),
        totals_query.all(),
    )
    .await?;

    let active = active_opt.unwrap_or_default();
    let total_rows = totals_res.results::<PlatformCountRow>()?;

    let mut total_android = 0u64;
    let mut total_ios = 0u64;
    for row in total_rows {
        match row.platform.as_str() {
            "android" => total_android = total_android.saturating_add(row.cnt),
            "ios" => total_ios = total_ios.saturating_add(row.cnt),
            _ => {}
        }
    }

    Ok(StatsResponse {
        dau: active.dau,
        wau: active.wau,
        total: total_android.saturating_add(total_ios),
        platforms: PlatformBreakdown {
            android: active.wau_android,
            ios: active.wau_ios,
        },
        total_platforms: PlatformBreakdown {
            android: total_android,
            ios: total_ios,
        },
    })
}

pub fn render_stats_html(stats: &StatsResponse, today: &str) -> String {
    format!(
        r#"<!doctype html>
<html lang="ru">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width,initial-scale=1">
  <title>Расписание 19 · Статистика</title>
  <style>
    :root {{
      --bg: #F4F4F5;
      --card: #FFFFFF;
      --border: rgba(24, 24, 27, 0.08);
      --text: #18181B;
      --muted: #71717A;
      --accent: #8C3B3E;
      --accent-fg: #FFFFFF;
      --pill: #E4E4E7;
    }}
    @media (prefers-color-scheme: dark) {{
      :root {{
        --bg: #111113;
        --card: #1D1D20;
        --border: rgba(244, 244, 245, 0.10);
        --text: #F4F4F5;
        --muted: #A1A1AA;
        --accent: #F2B8B5;
        --accent-fg: #3B1216;
        --pill: #2C2C31;
      }}
    }}
    * {{ box-sizing: border-box; }}
    body {{
      margin: 0;
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
      background: var(--bg);
      color: var(--text);
      line-height: 1.5;
    }}
    .wrap {{
      max-width: 720px;
      margin: 0 auto;
      padding: 32px 16px 40px;
    }}
    header {{
      margin-bottom: 24px;
    }}
    .badge {{
      display: inline-block;
      font-size: 12px;
      font-weight: 600;
      padding: 4px 10px;
      border-radius: 999px;
      background: var(--pill);
      color: var(--muted);
      margin-bottom: 10px;
    }}
    h1 {{
      margin: 0 0 6px;
      font-size: 26px;
      letter-spacing: -0.02em;
    }}
    .sub {{
      margin: 0;
      color: var(--muted);
      font-size: 14px;
    }}
    .grid {{
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
      gap: 12px;
      margin-bottom: 12px;
    }}
    .card {{
      background: var(--card);
      border: 1px solid var(--border);
      border-radius: 16px;
      padding: 18px 20px;
    }}
    .label {{
      font-size: 13px;
      color: var(--muted);
      margin-bottom: 6px;
    }}
    .value {{
      font-size: 34px;
      font-weight: 700;
      letter-spacing: -0.03em;
      color: var(--accent);
      line-height: 1.1;
    }}
    .platforms {{
      display: grid;
      grid-template-columns: 1fr 1fr;
      gap: 12px;
      margin-top: 8px;
    }}
    .plat-item {{
      background: var(--bg);
      border-radius: 12px;
      padding: 12px 14px;
    }}
    .plat-name {{
      font-size: 13px;
      font-weight: 600;
      margin-bottom: 4px;
    }}
    .plat-nums {{
      font-size: 14px;
      color: var(--muted);
    }}
    .plat-nums strong {{
      color: var(--text);
      font-size: 18px;
    }}
    .actions {{
      display: flex;
      flex-wrap: wrap;
      gap: 10px;
      margin-top: 20px;
    }}
    .btn {{
      display: inline-flex;
      align-items: center;
      justify-content: center;
      padding: 11px 18px;
      border-radius: 12px;
      font-size: 14px;
      font-weight: 600;
      text-decoration: none;
      transition: opacity 0.15s ease;
    }}
    .btn:hover {{ opacity: 0.88; }}
    .btn-primary {{
      background: var(--accent);
      color: var(--accent-fg);
    }}
    .btn-secondary {{
      background: var(--card);
      color: var(--text);
      border: 1px solid var(--border);
    }}
    footer {{
      margin-top: 24px;
      font-size: 13px;
      color: var(--muted);
    }}
  </style>
</head>
<body>
  <main class="wrap">
    <header>
      <span class="badge">Гимназия №19 · Казань · {today}</span>
      <h1>Расписание 19 · Статистика</h1>
      <p class="sub">Активные пользователи приложения и виджета на Android и iOS</p>
    </header>

    <section class="grid">
      <div class="card">
        <div class="label">Сегодня (DAU)</div>
        <div class="value">{dau}</div>
      </div>
      <div class="card">
        <div class="label">За неделю (WAU)</div>
        <div class="value">{wau}</div>
      </div>
      <div class="card">
        <div class="label">Всего установок</div>
        <div class="value">{total}</div>
      </div>
    </section>

    <section class="card">
      <div class="label">Разбивка по платформам (Android / iOS)</div>
      <div class="platforms">
        <div class="plat-item">
          <div class="plat-name">Android</div>
          <div class="plat-nums"><strong>{wau_android}</strong> за неделю · {total_android} всего</div>
        </div>
        <div class="plat-item">
          <div class="plat-name">iOS (Scriptable)</div>
          <div class="plat-nums"><strong>{wau_ios}</strong> за неделю · {total_ios} всего</div>
        </div>
      </div>
    </section>

    <div class="actions">
      <a class="btn btn-primary" href="https://github.com/seven7sas/gymn19-schedule/releases" target="_blank" rel="noopener">Android (APK)</a>
      <a class="btn btn-secondary" href="https://raw.githubusercontent.com/seven7sas/gymn19-schedule/master/ios/Gymn19.scriptable" target="_blank" rel="noopener">iOS (Scriptable)</a>
    </div>

    <footer>
      Подсчёт полностью анонимный: приложение генерирует случайный UUID и отправляет 1 пинг в сутки без персональных данных.
    </footer>
  </main>
</body>
</html>"#,
        today = today,
        dau = stats.dau,
        wau = stats.wau,
        total = stats.total,
        wau_android = stats.platforms.android,
        total_android = stats.total_platforms.android,
        wau_ios = stats.platforms.ios,
        total_ios = stats.total_platforms.ios,
    )
}
