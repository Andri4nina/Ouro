//! Reading your mail (IMAP, read only: messages stay unread) and your
//! calendar (its secret iCal address), as short texts for the AI to say.

use crate::config::Config;
use anyhow::{anyhow, Result};
use chrono::{Datelike, Duration as Days, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use std::time::Duration;

/// The latest mails: unread ones, or those matching `about` (sender or subject).
pub fn mails(cfg: &Config, about: &str, unread_only: bool) -> Result<String> {
    let m = &cfg.mail;
    if m.user.trim().is_empty() || m.app_password.trim().is_empty() {
        return Err(anyhow!(
            "boîte mail non configurée : l'utilisateur doit remplir [mail] dans sa configuration (adresse et mot de passe d'application)"
        ));
    }
    let tls = native_tls::TlsConnector::builder().build()?;
    let client = imap::connect(
        (m.imap_host.as_str(), m.imap_port),
        m.imap_host.as_str(),
        &tls,
    )?;
    let mut s = client
        .login(m.user.trim(), m.app_password.trim().replace(' ', ""))
        .map_err(|(e, _)| anyhow!("connexion refusée par la boîte mail : {e}"))?;
    // EXAMINE: read only, nothing gets marked as read.
    s.examine("INBOX")?;
    let unread = s.search("UNSEEN")?.len();
    let since = (Local::now() - Days::days(30))
        .format("%d-%b-%Y")
        .to_string();
    let words: Vec<String> = crate::words::words(about)
        .into_iter()
        .filter(|w| w.len() > 2 && w.is_ascii())
        .collect();
    let mut query = format!("SINCE {since}");
    if unread_only {
        query += " UNSEEN";
    }
    for w in &words {
        query += &format!(" OR FROM \"{w}\" SUBJECT \"{w}\"");
    }
    let mut ids: Vec<u32> = s.search(&query)?.into_iter().collect();
    ids.sort();
    let found = ids.len();
    let last: Vec<String> = ids.iter().rev().take(6).map(|i| i.to_string()).collect();
    let mut out = format!(
        "Boîte de {} : {unread} mail(s) non lu(s) au total. {found} mail(s) correspondant à la demande sur 30 jours{}.\n",
        m.user.trim(),
        if found > 6 { ", voici les 6 plus récents" } else { "" }
    );
    if !last.is_empty() {
        let fetched = s.fetch(last.join(","), "(RFC822.HEADER BODY.PEEK[TEXT])")?;
        let mut list: Vec<(i64, String)> = Vec::new();
        for f in fetched.iter() {
            let mut raw = f.header().unwrap_or_default().to_vec();
            raw.extend_from_slice(f.text().unwrap_or_default());
            let Ok(p) = mailparse::parse_mail(&raw) else {
                continue;
            };
            use mailparse::MailHeaderMap;
            let h = p.get_headers();
            let from = h.get_first_value("From").unwrap_or_default();
            let subject = h.get_first_value("Subject").unwrap_or_default();
            let date = h
                .get_first_value("Date")
                .and_then(|d| mailparse::dateparse(&d).ok())
                .unwrap_or(0);
            let when = Local
                .timestamp_opt(date, 0)
                .single()
                .map(|d| d.format("%d/%m %H:%M").to_string())
                .unwrap_or_default();
            let text = snippet(&p);
            list.push((
                date,
                format!("- {when}, de {from} : « {subject} » — {text}"),
            ));
        }
        list.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, l) in list {
            out += &l;
            out.push('\n');
        }
    }
    let _ = s.logout();
    Ok(out)
}

/// The start of a mail's text, without HTML.
fn snippet(p: &mailparse::ParsedMail) -> String {
    fn find(p: &mailparse::ParsedMail, kind: &str) -> Option<String> {
        if p.subparts.is_empty() {
            return (p.ctype.mimetype == kind).then(|| p.get_body().unwrap_or_default());
        }
        p.subparts.iter().find_map(|s| find(s, kind))
    }
    let text = find(p, "text/plain")
        .or_else(|| find(p, "text/html").map(|h| strip_html(&h)))
        .unwrap_or_default();
    let t: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    t.chars().take(220).collect()
}

fn strip_html(h: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in h.chars() {
        match c {
            '<' => tag = true,
            '>' => {
                tag = false;
                out.push(' ');
            }
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&nbsp;", " ").replace("&amp;", "&")
}

// ---------------------------------------------------------------- calendar

#[derive(Debug, Clone)]
struct Event {
    start: NaiveDateTime,
    all_day: bool,
    summary: String,
    location: String,
}

/// Events from `day` (0 today, 1 tomorrow) for `days` days.
pub fn agenda(cfg: &Config, day: u32, days: u32) -> Result<String> {
    let url = cfg.calendar_ics.trim();
    if url.is_empty() {
        return Err(anyhow!(
            "agenda non configuré : l'utilisateur doit coller l'adresse secrète iCal de son agenda dans calendar_ics"
        ));
    }
    let url = url.replacen("webcal://", "https://", 1);
    let ics = ureq::get(&url)
        .timeout(Duration::from_secs(10))
        .call()?
        .into_string()?;
    let from = Local::now().date_naive() + Days::days(day as i64);
    let to = from + Days::days(days.max(1) as i64);
    let mut ev = events(&ics, from, to);
    ev.sort_by_key(|e| e.start);
    let span = match (day, days) {
        (0, 1) => "aujourd'hui".to_string(),
        (1, 1) => "demain".to_string(),
        _ => format!(
            "du {} au {}",
            from.format("%d/%m"),
            (to - Days::days(1)).format("%d/%m")
        ),
    };
    if ev.is_empty() {
        return Ok(format!("Agenda {span} : rien de prévu."));
    }
    let mut out = format!("Agenda {span} :\n");
    for e in ev {
        let when = if e.all_day {
            format!("{} (toute la journée)", e.start.format("%d/%m"))
        } else {
            e.start.format("%d/%m à %H:%M").to_string()
        };
        out += &format!("- {when} : {}", e.summary);
        if !e.location.is_empty() {
            out += &format!(" ({})", e.location);
        }
        out.push('\n');
    }
    Ok(out)
}

/// A date-time of iCal, in local time.
fn ics_time(params: &str, v: &str) -> Option<(NaiveDateTime, bool)> {
    let v = v.trim();
    if params.contains("VALUE=DATE") || v.len() == 8 {
        let d = NaiveDate::parse_from_str(v, "%Y%m%d").ok()?;
        return Some((d.and_hms_opt(0, 0, 0)?, true));
    }
    let t = NaiveDateTime::parse_from_str(v.trim_end_matches('Z'), "%Y%m%dT%H%M%S").ok()?;
    if v.ends_with('Z') {
        return Some((
            Utc.from_utc_datetime(&t)
                .with_timezone(&Local)
                .naive_local(),
            false,
        ));
    }
    Some((t, false))
}

fn events(ics: &str, from: NaiveDate, to: NaiveDate) -> Vec<Event> {
    // Unfold continued lines.
    let mut lines: Vec<String> = Vec::new();
    for l in ics.lines() {
        if (l.starts_with(' ') || l.starts_with('\t')) && !lines.is_empty() {
            lines.last_mut().unwrap().push_str(&l[1..]);
        } else {
            lines.push(l.to_string());
        }
    }
    let mut out = Vec::new();
    let mut cur: Option<Vec<(String, String, String)>> = None;
    for l in lines {
        if l == "BEGIN:VEVENT" {
            cur = Some(Vec::new());
            continue;
        }
        if l == "END:VEVENT" {
            if let Some(props) = cur.take() {
                expand(&props, from, to, &mut out);
            }
            continue;
        }
        if let Some(props) = cur.as_mut() {
            if let Some((k, v)) = l.split_once(':') {
                let (name, params) = k.split_once(';').unwrap_or((k, ""));
                props.push((name.to_string(), params.to_string(), v.to_string()));
            }
        }
    }
    out
}

fn expand(
    props: &[(String, String, String)],
    from: NaiveDate,
    to: NaiveDate,
    out: &mut Vec<Event>,
) {
    let get = |n: &str| props.iter().find(|(k, _, _)| k == n);
    let Some((_, p, v)) = get("DTSTART") else {
        return;
    };
    let Some((start, all_day)) = ics_time(p, v) else {
        return;
    };
    if get("STATUS").map_or(false, |(_, _, s)| s == "CANCELLED") {
        return;
    }
    let text = |n: &str| {
        get(n)
            .map(|(_, _, v)| {
                v.replace("\\,", ",")
                    .replace("\\n", " ")
                    .replace("\\;", ";")
            })
            .unwrap_or_default()
    };
    let ev = Event {
        start,
        all_day,
        summary: text("SUMMARY"),
        location: text("LOCATION"),
    };
    let excluded: Vec<NaiveDate> = props
        .iter()
        .filter(|(k, _, _)| k == "EXDATE")
        .flat_map(|(_, p, v)| {
            v.split(',')
                .filter_map(|x| ics_time(p, x))
                .map(|(t, _)| t.date())
                .collect::<Vec<_>>()
        })
        .collect();
    let within = |d: NaiveDate| d >= from && d < to && !excluded.contains(&d);
    let Some((_, _, rule)) = get("RRULE") else {
        if within(start.date()) {
            out.push(ev);
        }
        return;
    };
    // Repeating events: daily and weekly rules (with BYDAY), enough for
    // classes and meetings.
    let part = |k: &str| {
        rule.split(';')
            .find_map(|x| x.strip_prefix(&format!("{k}=")).map(String::from))
    };
    let step = part("INTERVAL")
        .and_then(|i| i.parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);
    let until = part("UNTIL")
        .and_then(|u| ics_time("", &u))
        .map(|(t, _)| t.date());
    let count = part("COUNT").and_then(|c| c.parse::<usize>().ok());
    let days: Vec<u32> = part("BYDAY")
        .map(|b| {
            b.split(',')
                .filter_map(|d| {
                    ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]
                        .iter()
                        .position(|x| d.ends_with(x))
                        .map(|i| i as u32)
                })
                .collect()
        })
        .unwrap_or_default();
    let freq = part("FREQ").unwrap_or_default();
    let mut d = start.date();
    let mut n = 0usize;
    while d < to {
        if until.map_or(false, |u| d > u) || count.map_or(false, |c| n >= c) {
            break;
        }
        let hit = match freq.as_str() {
            "DAILY" => (d - start.date()).num_days() % step == 0,
            "WEEKLY" => {
                let weeks = (d - start.date()).num_days().div_euclid(7);
                let day_ok = if days.is_empty() {
                    d.weekday() == start.date().weekday()
                } else {
                    days.contains(&d.weekday().num_days_from_monday())
                };
                weeks % step == 0 && day_ok
            }
            "MONTHLY" => d.day() == start.date().day(),
            "YEARLY" => d.day() == start.date().day() && d.month() == start.date().month(),
            _ => d == start.date(),
        };
        if hit {
            n += 1;
            if within(d) {
                let mut e = ev.clone();
                e.start = d.and_time(start.time());
                out.push(e);
            }
        }
        d += Days::days(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_single_and_weekly_events() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20261210T140000\r\nSUMMARY:Soutenance\r\nLOCATION:Salle 2\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20261201\r\nRRULE:FREQ=WEEKLY;BYDAY=TU,TH\r\nSUMMARY:Cours de\r\n  Rust\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let d = |s| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let ev = events(ics, d("2026-12-10"), d("2026-12-11"));
        let names: Vec<&str> = ev.iter().map(|e| e.summary.as_str()).collect();
        assert_eq!(names, vec!["Soutenance", "Cours de Rust"]); // 10/12/2026 is a Thursday
        assert!(events(ics, d("2026-12-09"), d("2026-12-10")).is_empty());
    }
}
