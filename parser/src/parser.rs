use std::collections::{BTreeMap, HashMap};

use crate::models::{BaseLesson, RoomSlot, TeacherBaseLesson};

/// Normalizes a class, teacher, or room identifier for case- and whitespace-insensitive matching.
pub fn normalize_class_key(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

pub fn normalize_text_key(value: &str) -> String {
    clean_whitespace(value).to_lowercase()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassIndexEntry {
    pub file_name: String,
    pub class_names: Vec<String>,
}

/// Parses `data/classes/index.html` (decoded from Windows-1251) into `(file_name, class_names)` entries.
pub fn parse_classes_index(html: &str) -> Vec<ClassIndexEntry> {
    let mut entries = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut pos = 0;

    while let Some(href_rel) = lower[pos..].find("<a ") {
        let a_start = pos + href_rel;
        let Some(tag_end_rel) = lower[a_start..].find('>') else {
            break;
        };
        let tag_end = a_start + tag_end_rel + 1;
        let Some(close_rel) = lower[tag_end..].find("</a>") else {
            break;
        };
        let close_start = tag_end + close_rel;

        let tag_attr = &html[a_start..tag_end];
        let body = &html[tag_end..close_start];

        if let Some(file_name) = extract_index_filename(tag_attr) {
            let classes_part = body.split(" - ").next().unwrap_or(body);
            let class_names: Vec<String> = classes_part
                .split(',')
                .map(clean_whitespace)
                .filter(|s| !s.is_empty())
                .collect();
            if !class_names.is_empty() {
                entries.push(ClassIndexEntry {
                    file_name,
                    class_names,
                });
            }
        }

        pos = close_start + 4;
    }

    entries
}

/// Extracts unique `indexN.html` filenames referenced in an index HTML page.
pub fn extract_index_pages(html: &str) -> Vec<String> {
    let mut pages = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut pos = 0;

    while let Some(href_rel) = lower[pos..].find("<a ") {
        let a_start = pos + href_rel;
        let Some(tag_end_rel) = lower[a_start..].find('>') else {
            break;
        };
        let tag_end = a_start + tag_end_rel + 1;
        if let Some(file_name) = extract_index_filename(&html[a_start..tag_end])
            && !pages.contains(&file_name)
        {
            pages.push(file_name);
        }
        pos = tag_end;
    }

    pages
}

pub fn find_class_file(entries: &[ClassIndexEntry], target_class: &str) -> Option<String> {
    let target_key = normalize_class_key(target_class);
    entries
        .iter()
        .find(|entry| {
            entry
                .class_names
                .iter()
                .any(|name| normalize_class_key(name) == target_key)
        })
        .map(|entry| entry.file_name.clone())
}

fn extract_index_filename(tag: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut search = 0;
    while let Some(idx) = lower[search..].find("index") {
        let start = search + idx;
        let rest = &lower[start + 5..];
        let digits_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits_len > 0 {
            let after_digits = &rest[digits_len..];
            if after_digits.starts_with(".html") {
                return Some(lower[start..start + 5 + digits_len + 5].to_string());
            }
            if after_digits.starts_with(".htm") {
                return Some(lower[start..start + 5 + digits_len + 4].to_string());
            }
        }
        search = start + 5;
    }
    None
}

/// Parses a `data/classes/indexN.html` page (decoded from Windows-1251) for a class and weekday.
pub fn parse_class_schedule_page(
    html: &str,
    target_class: &str,
    day_name: &str,
) -> Option<(String, Vec<BaseLesson>)> {
    let target_key = normalize_class_key(target_class);
    let target_day_lower = day_name.trim().to_lowercase();
    let lower = html.to_ascii_lowercase();

    let mut pos = 0;
    while let Some(h2_rel) = lower[pos..].find("<h2") {
        let h2_start = pos + h2_rel;
        let Some(h2_gt) = lower[h2_start..].find('>') else {
            break;
        };
        let h2_body_start = h2_start + h2_gt + 1;
        let Some(h2_close) = lower[h2_body_start..].find("</h2>") else {
            break;
        };
        let heading = clean_cell_html(&html[h2_body_start..h2_body_start + h2_close]);
        let heading_day = heading
            .split_once('-')
            .map(|(left, right)| (left.trim().to_lowercase(), right.trim().to_lowercase()));

        let is_matching_day = matches!(
            heading_day,
            Some((ref prefix, ref day)) if prefix == "день" && *day == target_day_lower
        );

        let after_h2 = h2_body_start + h2_close + 5;
        if is_matching_day && let Some(tbl_rel) = lower[after_h2..].find("<table") {
            let tbl_start = after_h2 + tbl_rel;
            if let Some(tbl_end_rel) = lower[tbl_start..].find("</table>") {
                let table_html = &html[tbl_start..tbl_start + tbl_end_rel + 8];
                return parse_day_table(table_html, &target_key);
            }
        }

        pos = after_h2;
    }

    None
}

fn parse_day_table(table_html: &str, target_key: &str) -> Option<(String, Vec<BaseLesson>)> {
    let rows = extract_rows(table_html);
    if rows.len() < 3 {
        return None;
    }

    let header_cells = extract_cells(rows[0]);
    let mut class_col_idx = None;
    let mut canonical_name = String::new();

    for (idx, cell) in header_cells.iter().skip(1).enumerate() {
        let name = clean_cell_html(cell);
        if normalize_class_key(&name) == target_key {
            class_col_idx = Some(idx);
            canonical_name = name;
            break;
        }
    }

    let col_idx = class_col_idx?;
    let subj_cell_idx = 1 + col_idx * 2;
    let room_cell_idx = 2 + col_idx * 2;

    let mut lessons = Vec::new();
    for row in rows.iter().skip(2) {
        let cells = extract_cells(row);
        if cells.is_empty() {
            continue;
        }
        let num_str = clean_cell_html(cells[0]);
        let Ok(num) = num_str.parse::<u8>() else {
            continue;
        };
        if num == 0 {
            continue;
        }

        let subject = cells
            .get(subj_cell_idx)
            .map(|c| clean_cell_html(c))
            .unwrap_or_default();
        let room = cells
            .get(room_cell_idx)
            .map(|c| clean_cell_html(c))
            .unwrap_or_default();

        lessons.push(BaseLesson { num, subject, room });
    }

    if let Some(last_non_empty) = lessons
        .iter()
        .rposition(|l| !l.subject.is_empty() || !l.room.is_empty())
    {
        lessons.truncate(last_non_empty + 1);
    } else {
        lessons.clear();
    }

    Some((canonical_name, lessons))
}

/// Parses `data/teachers/indexN.html` pages into `teacher_name -> day_name -> Vec<TeacherBaseLesson>`.
pub fn parse_teachers_pages(
    pages: &[String],
) -> BTreeMap<String, HashMap<String, Vec<TeacherBaseLesson>>> {
    let mut teachers: BTreeMap<String, HashMap<String, Vec<TeacherBaseLesson>>> = BTreeMap::new();

    for html in pages {
        let lower = html.to_ascii_lowercase();
        let mut pos = 0;

        while let Some(tbl_rel) = lower[pos..].find("<table") {
            let tbl_start = pos + tbl_rel;
            let Some(tbl_end_rel) = lower[tbl_start..].find("</table>") else {
                break;
            };
            let table_html = &html[tbl_start..tbl_start + tbl_end_rel + 8];
            let rows = extract_rows(table_html);

            if rows.len() >= 4 {
                let day_cells = extract_cells(rows[0]);
                let day = day_cells
                    .last()
                    .map(|c| clean_cell_html(c))
                    .unwrap_or_default();
                let numbers: Vec<u8> = extract_cells(rows[1])
                    .into_iter()
                    .filter_map(|c| clean_cell_html(c).parse::<u8>().ok())
                    .filter(|&n| n > 0)
                    .collect();

                if !day.is_empty() && !numbers.is_empty() {
                    for row in rows.iter().skip(3) {
                        let cells = extract_cells(row);
                        let Some(teacher_cell) = cells.get(1) else {
                            continue;
                        };
                        let teacher = clean_cell_html(teacher_cell);
                        if teacher.is_empty() {
                            continue;
                        }

                        let day_map = teachers.entry(teacher).or_default();
                        let day_lessons = day_map.entry(day.clone()).or_default();

                        for (i, &num) in numbers.iter().enumerate() {
                            let class_name = cells
                                .get(2 + i * 2)
                                .map(|c| clean_cell_html(c))
                                .unwrap_or_default();
                            let room = cells
                                .get(3 + i * 2)
                                .map(|c| clean_cell_html(c))
                                .unwrap_or_default();
                            if !class_name.is_empty() || !room.is_empty() {
                                day_lessons.push(TeacherBaseLesson {
                                    num,
                                    class_name,
                                    room,
                                });
                            }
                        }
                    }
                }
            }

            pos = tbl_start + tbl_end_rel + 8;
        }
    }

    teachers
}

/// Parses `data/rooms/index.html` (or `indexN.html`) into `room_name -> day_name -> Vec<RoomSlot>`.
pub fn parse_rooms_pages(pages: &[String]) -> BTreeMap<String, HashMap<String, Vec<RoomSlot>>> {
    let mut rooms: BTreeMap<String, HashMap<String, Vec<RoomSlot>>> = BTreeMap::new();

    for html in pages {
        let lower = html.to_ascii_lowercase();
        let mut pos = 0;

        while let Some(h2_rel) = lower[pos..].find("<h2") {
            let h2_start = pos + h2_rel;
            let Some(h2_gt) = lower[h2_start..].find('>') else {
                break;
            };
            let h2_body_start = h2_start + h2_gt + 1;
            let Some(h2_close) = lower[h2_body_start..].find("</h2>") else {
                break;
            };
            let room_name = clean_cell_html(&html[h2_body_start..h2_body_start + h2_close]);
            let after_h2 = h2_body_start + h2_close + 5;

            if !room_name.is_empty()
                && let Some(tbl_rel) = lower[after_h2..].find("<table")
            {
                let tbl_start = after_h2 + tbl_rel;
                if let Some(tbl_end_rel) = lower[tbl_start..].find("</table>") {
                    let table_html = &html[tbl_start..tbl_start + tbl_end_rel + 8];
                    let rows = extract_rows(table_html);
                    if rows.len() >= 3 {
                        let days: Vec<String> = extract_cells(rows[0])
                            .into_iter()
                            .skip(1)
                            .map(clean_cell_html)
                            .collect();

                        let room_days = rooms.entry(room_name).or_default();
                        for row in rows.iter().skip(2) {
                            let cells = extract_cells(row);
                            if cells.is_empty() {
                                continue;
                            }
                            let Ok(num) = clean_cell_html(cells[0]).parse::<u8>() else {
                                continue;
                            };
                            if num == 0 {
                                continue;
                            }
                            for (i, day) in days.iter().enumerate() {
                                if day.is_empty() {
                                    continue;
                                }
                                let raw = cells
                                    .get(i + 1)
                                    .map(|c| clean_cell_html(c))
                                    .unwrap_or_default();
                                if raw.is_empty() {
                                    continue;
                                }
                                let (class_names, teacher, subject) = parse_room_cell(&raw);
                                room_days.entry(day.clone()).or_default().push(RoomSlot {
                                    num,
                                    class_names,
                                    teacher,
                                    subject,
                                    raw_occupied: true,
                                });
                            }
                        }
                    }
                    pos = tbl_start + tbl_end_rel + 8;
                    continue;
                }
            }

            pos = after_h2;
        }
    }

    rooms
}

/// Parses `"1а, 1б, Мавлютова М., Нач.школа"` (mirrors `roomCellData` in `app.js`).
fn parse_room_cell(raw: &str) -> (Vec<String>, String, String) {
    let mut parts: Vec<String> = raw
        .split(',')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();

    let mut class_names = Vec::new();
    while let Some(first) = parts.first() {
        if looks_like_class_name(first) {
            class_names.push(parts.remove(0));
        } else {
            break;
        }
    }

    if class_names.is_empty() {
        return (Vec::new(), String::new(), raw.to_string());
    }

    let teacher = if !parts.is_empty() {
        parts.remove(0)
    } else {
        String::new()
    };
    let subject = parts.join(", ");
    (class_names, teacher, subject)
}

fn looks_like_class_name(s: &str) -> bool {
    let mut chars = s.chars().peekable();
    let mut digit_count = 0;
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            digit_count += 1;
            chars.next();
        } else {
            break;
        }
    }
    if !(1..=2).contains(&digit_count) {
        return false;
    }
    let rest: String = chars.collect();
    !rest.is_empty()
        && rest
            .chars()
            .all(|c| c.is_alphabetic() || c.is_ascii_digit())
}

fn extract_rows(table_html: &str) -> Vec<&str> {
    let lower = table_html.to_ascii_lowercase();
    let mut rows = Vec::new();
    let mut pos = 0;

    while let Some(tr_rel) = lower[pos..].find("<tr") {
        let tr_start = pos + tr_rel;
        let Some(gt) = lower[tr_start..].find('>') else {
            break;
        };
        let body_start = tr_start + gt + 1;
        let next_close = lower[body_start..].find("</tr>");
        let next_open = lower[body_start..].find("<tr");

        let end = match (next_close, next_open) {
            (Some(c), Some(o)) if o < c => body_start + o,
            (Some(c), _) => body_start + c,
            (None, Some(o)) => body_start + o,
            (None, None) => table_html.len(),
        };

        rows.push(&table_html[body_start..end]);
        pos = end;
    }

    rows
}

fn extract_cells(row_html: &str) -> Vec<&str> {
    let lower = row_html.to_ascii_lowercase();
    let mut cells = Vec::new();
    let mut pos = 0;

    while pos < lower.len() {
        let next_td = lower[pos..].find("<td");
        let next_th = lower[pos..].find("<th");
        let (cell_rel, close_tag) = match (next_td, next_th) {
            (Some(d), Some(h)) => {
                if d < h {
                    (d, "</td>")
                } else {
                    (h, "</th>")
                }
            }
            (Some(d), None) => (d, "</td>"),
            (None, Some(h)) => (h, "</th>"),
            (None, None) => break,
        };

        let cell_start = pos + cell_rel;
        let Some(gt) = lower[cell_start..].find('>') else {
            break;
        };
        let body_start = cell_start + gt + 1;
        let body_end = lower[body_start..]
            .find(close_tag)
            .map(|rel| body_start + rel)
            .unwrap_or(row_html.len());

        cells.push(&row_html[body_start..body_end]);
        pos = (body_end + close_tag.len()).min(row_html.len());
    }

    cells
}

/// Replaces `<br>` with subgroup separators (`" / "`), strips HTML tags, and decodes entities.
pub fn clean_cell_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(rel_end) = raw[i..].find('>')
        {
            let tag = &raw[i + 1..i + rel_end];
            let tag_name = tag.trim().trim_start_matches('/').to_ascii_lowercase();
            if tag_name == "br" || tag_name.starts_with("br ") || tag_name == "br/" {
                out.push('\n');
            }
            i += rel_end + 1;
            continue;
        }
        let Some(ch) = raw[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }

    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&NBSP;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace('\u{00a0}', " ");

    let parts: Vec<String> = decoded
        .split('\n')
        .map(clean_whitespace)
        .filter(|s| !s.is_empty())
        .collect();

    parts.join(" / ")
}

fn clean_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_classes_index_fixture() {
        let raw = include_bytes!("../tests/fixtures/classes-index.html");
        let (decoded, _, _) = encoding_rs::WINDOWS_1251.decode(raw);
        let entries = parse_classes_index(&decoded);

        assert!(entries.len() >= 16);
        assert_eq!(
            find_class_file(&entries, "9а").as_deref(),
            Some("index6.html")
        );
        assert_eq!(
            find_class_file(&entries, "9А").as_deref(),
            Some("index6.html")
        );
        assert_eq!(
            find_class_file(&entries, "9и").as_deref(),
            Some("index7.html")
        );
        assert_eq!(
            find_class_file(&entries, "10 Матем").as_deref(),
            Some("index7.html")
        );
    }

    #[test]
    fn parses_real_subgroups_fixture() {
        let raw = include_bytes!("../tests/fixtures/classes-index7.html");
        let (decoded, _, _) = encoding_rs::WINDOWS_1251.decode(raw);

        let (name, lessons) = parse_class_schedule_page(&decoded, "9и", "Понедельник")
            .expect("9и should exist on Monday in index7.html");
        assert_eq!(name, "9и");

        let l1 = lessons.iter().find(|l| l.num == 1).unwrap();
        assert_eq!(l1.subject, "Англ.язык");
        assert_eq!(l1.room, "218");

        let l3 = lessons.iter().find(|l| l.num == 3).unwrap();
        assert_eq!(l3.subject, "Информатика / Англ.язык");
        assert_eq!(l3.room, "211а / 218");

        let (name_9v, lessons_9v) =
            parse_class_schedule_page(&decoded, "9в", "Понедельник").unwrap();
        assert_eq!(name_9v, "9в");
        let l2 = lessons_9v.iter().find(|l| l.num == 2).unwrap();
        assert_eq!(l2.subject, "Технология");
        assert_eq!(l2.room, "Техн.мальчики / Техн.девочки");
    }

    #[test]
    fn parses_real_teachers_fixtures() {
        let idx_raw = include_bytes!("../tests/fixtures/teachers-index.html");
        let (idx_decoded, _, _) = encoding_rs::WINDOWS_1251.decode(idx_raw);
        let pages = extract_index_pages(&idx_decoded);
        assert_eq!(pages, vec!["index0.html", "index1.html", "index2.html"]);

        let page0_raw = include_bytes!("../tests/fixtures/teachers-index0.html");
        let (page0_decoded, _, _) = encoding_rs::WINDOWS_1251.decode(page0_raw);
        let map = parse_teachers_pages(&[page0_decoded.into_owned()]);
        assert!(!map.is_empty());
        assert!(map.contains_key("Аванти") || map.contains_key("Alexandro"));
    }

    #[test]
    fn parses_real_rooms_fixture() {
        let raw = include_bytes!("../tests/fixtures/rooms-index.html");
        let (decoded, _, _) = encoding_rs::WINDOWS_1251.decode(raw);
        let rooms = parse_rooms_pages(&[decoded.into_owned()]);
        assert!(rooms.len() >= 30);

        let room101 = rooms.get("101").expect("room 101 should exist");
        let monday = room101.get("Понедельник").expect("Monday should exist");
        let l1 = monday.iter().find(|s| s.num == 1).unwrap();
        assert_eq!(l1.class_names, vec!["1а"]);
        assert_eq!(l1.teacher, "Мавлютова М.");
        assert_eq!(l1.subject, "Нач.школа");
    }
}
