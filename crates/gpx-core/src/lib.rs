//! GPX -> KML / KMZ / XLSX conversion core.
//!
//! Pure Rust, no filesystem or network access, so the same code runs
//! natively (tests, CLI) and in the browser via WebAssembly.

use std::io::{Cursor, Write};

use quick_xml::events::Event;
use quick_xml::Reader;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Point {
    pub lat: f64,
    pub lon: f64,
    pub ele: Option<f64>,
    pub time: Option<String>,
    pub name: Option<String>,
    pub desc: Option<String>,
    pub sym: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Route {
    pub name: Option<String>,
    pub points: Vec<Point>,
}

#[derive(Debug, Clone, Default)]
pub struct Track {
    pub name: Option<String>,
    pub segments: Vec<Vec<Point>>,
}

impl Track {
    pub fn point_count(&self) -> usize {
        self.segments.iter().map(|s| s.len()).sum()
    }
}

#[derive(Debug, Clone, Default)]
pub struct GpxData {
    pub waypoints: Vec<Point>,
    pub routes: Vec<Route>,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Default)]
pub struct Summary {
    pub waypoints: usize,
    pub routes: usize,
    pub route_points: usize,
    pub tracks: usize,
    pub track_points: usize,
    pub track_distance_km: f64,
    pub ele_min: Option<f64>,
    pub ele_max: Option<f64>,
}

impl GpxData {
    pub fn summary(&self) -> Summary {
        let mut s = Summary {
            waypoints: self.waypoints.len(),
            routes: self.routes.len(),
            route_points: self.routes.iter().map(|r| r.points.len()).sum(),
            tracks: self.tracks.len(),
            track_points: self.tracks.iter().map(|t| t.point_count()).sum(),
            ..Default::default()
        };
        let visit = |p: &Point, s: &mut Summary| {
            if let Some(e) = p.ele {
                s.ele_min = Some(s.ele_min.map_or(e, |v: f64| v.min(e)));
                s.ele_max = Some(s.ele_max.map_or(e, |v: f64| v.max(e)));
            }
        };
        for p in &self.waypoints {
            visit(p, &mut s);
        }
        for r in &self.routes {
            for p in &r.points {
                visit(p, &mut s);
            }
        }
        for t in &self.tracks {
            for seg in &t.segments {
                for w in seg.windows(2) {
                    s.track_distance_km += haversine_km(&w[0], &w[1]);
                }
                for p in seg {
                    visit(p, &mut s);
                }
            }
        }
        s
    }
}

pub fn haversine_km(a: &Point, b: &Point) -> f64 {
    const R: f64 = 6371.0088;
    let dlat = (b.lat - a.lat).to_radians();
    let dlon = (b.lon - a.lon).to_radians();
    let lat1 = a.lat.to_radians();
    let lat2 = b.lat.to_radians();
    let h = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * R * h.sqrt().asin()
}

// ---------------------------------------------------------------------------
// GPX parsing
// ---------------------------------------------------------------------------

#[derive(PartialEq, Clone, Copy)]
enum PointKind {
    Waypoint,
    RoutePoint,
    TrackPoint,
}

/// Parse GPX 1.1 (and 1.0) bytes. Extensions and unknown elements are ignored.
pub fn parse_gpx(input: &[u8]) -> Result<GpxData, String> {
    // Strip a UTF-8 BOM if present.
    let input = input.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(input);
    if input.is_empty() {
        return Err("The file is empty.".to_string());
    }

    let mut reader = Reader::from_reader(input);
    reader.config_mut().trim_text(false);

    let mut data = GpxData::default();
    let mut stack: Vec<String> = Vec::new();
    let mut saw_gpx_root = false;

    let mut cur_point: Option<(PointKind, Point)> = None;
    let mut cur_route: Option<Route> = None;
    let mut cur_track: Option<Track> = None;
    let mut cur_segment: Option<Vec<Point>> = None;
    // Text of the innermost element currently being read.
    let mut text_buf = String::new();

    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Err(e) => {
                return Err(format!(
                    "Could not parse this file as GPX (XML error at byte {}: {}).",
                    reader.buffer_position(),
                    e
                ));
            }
            Ok(Event::Eof) => break,
            Ok(Event::Start(e)) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if stack.is_empty() {
                    if tag != "gpx" {
                        return Err(
                            "This file does not look like a GPX file (root element is not <gpx>)."
                                .to_string(),
                        );
                    }
                    saw_gpx_root = true;
                }
                match tag.as_str() {
                    "wpt" | "rtept" | "trkpt" => {
                        let kind = match tag.as_str() {
                            "wpt" => PointKind::Waypoint,
                            "rtept" => PointKind::RoutePoint,
                            _ => PointKind::TrackPoint,
                        };
                        let mut p = Point::default();
                        let mut have_lat = false;
                        let mut have_lon = false;
                        for attr in e.attributes().flatten() {
                            let key =
                                String::from_utf8_lossy(attr.key.local_name().as_ref()).into_owned();
                            if key == "lat" || key == "lon" {
                                if let Ok(v) = attr.unescape_value() {
                                    if let Ok(n) = v.trim().parse::<f64>() {
                                        if key == "lat" {
                                            p.lat = n;
                                            have_lat = true;
                                        } else {
                                            p.lon = n;
                                            have_lon = true;
                                        }
                                    }
                                }
                            }
                        }
                        if have_lat && have_lon && p.lat.is_finite() && p.lon.is_finite() {
                            cur_point = Some((kind, p));
                        } else {
                            cur_point = None;
                        }
                    }
                    "rte" => cur_route = Some(Route::default()),
                    "trk" => cur_track = Some(Track::default()),
                    "trkseg" => cur_segment = Some(Vec::new()),
                    _ => {}
                }
                stack.push(tag);
                text_buf.clear();
            }
            Ok(Event::Empty(e)) => {
                // Self-closing point, e.g. <wpt lat=".." lon=".."/>
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if matches!(tag.as_str(), "wpt" | "rtept" | "trkpt") {
                    let mut p = Point::default();
                    let (mut have_lat, mut have_lon) = (false, false);
                    for attr in e.attributes().flatten() {
                        let key =
                            String::from_utf8_lossy(attr.key.local_name().as_ref()).into_owned();
                        if key == "lat" || key == "lon" {
                            if let Ok(v) = attr.unescape_value() {
                                if let Ok(n) = v.trim().parse::<f64>() {
                                    if key == "lat" {
                                        p.lat = n;
                                        have_lat = true;
                                    } else {
                                        p.lon = n;
                                        have_lon = true;
                                    }
                                }
                            }
                        }
                    }
                    if have_lat && have_lon {
                        push_point(
                            &mut data,
                            &mut cur_route,
                            &mut cur_segment,
                            match tag.as_str() {
                                "wpt" => PointKind::Waypoint,
                                "rtept" => PointKind::RoutePoint,
                                _ => PointKind::TrackPoint,
                            },
                            p,
                        );
                    }
                }
            }
            Ok(Event::Text(e)) => {
                if let Ok(t) = e.unescape() {
                    text_buf.push_str(&t);
                }
            }
            Ok(Event::CData(e)) => {
                text_buf.push_str(&String::from_utf8_lossy(&e));
            }
            Ok(Event::End(e)) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                let parent = if stack.len() >= 2 {
                    stack[stack.len() - 2].clone()
                } else {
                    String::new()
                };
                let in_extensions = stack.iter().any(|t| t == "extensions");
                let text = text_buf.trim().to_string();

                if !in_extensions && !text.is_empty() {
                    match (parent.as_str(), tag.as_str()) {
                        ("wpt" | "rtept" | "trkpt", "name") => {
                            if let Some((_, p)) = &mut cur_point {
                                p.name = Some(text.clone());
                            }
                        }
                        ("wpt" | "rtept" | "trkpt", "desc") => {
                            if let Some((_, p)) = &mut cur_point {
                                p.desc = Some(text.clone());
                            }
                        }
                        ("wpt" | "rtept" | "trkpt", "sym") => {
                            if let Some((_, p)) = &mut cur_point {
                                p.sym = Some(text.clone());
                            }
                        }
                        ("wpt" | "rtept" | "trkpt", "time") => {
                            if let Some((_, p)) = &mut cur_point {
                                p.time = Some(text.clone());
                            }
                        }
                        ("wpt" | "rtept" | "trkpt", "ele") => {
                            if let Some((_, p)) = &mut cur_point {
                                p.ele = text.parse::<f64>().ok().filter(|v| v.is_finite());
                            }
                        }
                        ("rte", "name") => {
                            if let Some(r) = &mut cur_route {
                                r.name = Some(text.clone());
                            }
                        }
                        ("trk", "name") => {
                            if let Some(t) = &mut cur_track {
                                t.name = Some(text.clone());
                            }
                        }
                        _ => {}
                    }
                }

                match tag.as_str() {
                    "wpt" | "rtept" | "trkpt" => {
                        if let Some((kind, p)) = cur_point.take() {
                            push_point(&mut data, &mut cur_route, &mut cur_segment, kind, p);
                        }
                    }
                    "rte" => {
                        if let Some(r) = cur_route.take() {
                            if !r.points.is_empty() {
                                data.routes.push(r);
                            }
                        }
                    }
                    "trkseg" => {
                        if let (Some(seg), Some(t)) = (cur_segment.take(), &mut cur_track) {
                            if !seg.is_empty() {
                                t.segments.push(seg);
                            }
                        }
                    }
                    "trk" => {
                        if let Some(t) = cur_track.take() {
                            if t.point_count() > 0 {
                                data.tracks.push(t);
                            }
                        }
                    }
                    _ => {}
                }
                stack.pop();
                text_buf.clear();
            }
            Ok(_) => {}
        }
        buf.clear();
    }

    if !saw_gpx_root {
        return Err("This file does not look like a GPX file.".to_string());
    }
    if data.waypoints.is_empty() && data.routes.is_empty() && data.tracks.is_empty() {
        return Err("No waypoints, routes, or tracks were found in this GPX file.".to_string());
    }
    Ok(data)
}

fn push_point(
    data: &mut GpxData,
    cur_route: &mut Option<Route>,
    cur_segment: &mut Option<Vec<Point>>,
    kind: PointKind,
    p: Point,
) {
    match kind {
        PointKind::Waypoint => data.waypoints.push(p),
        PointKind::RoutePoint => {
            if let Some(r) = cur_route {
                r.points.push(p);
            }
        }
        PointKind::TrackPoint => {
            if let Some(seg) = cur_segment {
                seg.push(p);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// KML / KMZ writing
// ---------------------------------------------------------------------------

pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

fn coord(p: &Point) -> String {
    match p.ele {
        Some(e) => format!("{:.7},{:.7},{:.1}", p.lon, p.lat, e),
        None => format!("{:.7},{:.7}", p.lon, p.lat),
    }
}

pub fn to_kml(data: &GpxData, doc_name: &str) -> String {
    let mut k = String::with_capacity(4096);
    k.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    k.push_str("<kml xmlns=\"http://www.opengis.net/kml/2.2\">\n<Document>\n");
    k.push_str(&format!("<name>{}</name>\n", xml_escape(doc_name)));
    k.push_str(
        "<Style id=\"waypoint\"><IconStyle><scale>1.0</scale><Icon>\
         <href>https://maps.google.com/mapfiles/kml/paddle/red-circle.png</href>\
         </Icon></IconStyle></Style>\n",
    );
    k.push_str(
        "<Style id=\"trackline\"><LineStyle><color>ff0000ff</color><width>3</width>\
         </LineStyle></Style>\n",
    );
    k.push_str(
        "<Style id=\"routeline\"><LineStyle><color>ffff7800</color><width>3</width>\
         </LineStyle></Style>\n",
    );

    if !data.waypoints.is_empty() {
        k.push_str("<Folder>\n<name>Waypoints</name>\n");
        for (i, p) in data.waypoints.iter().enumerate() {
            let name = p
                .name
                .clone()
                .unwrap_or_else(|| format!("Waypoint {}", i + 1));
            k.push_str("<Placemark>\n");
            k.push_str(&format!("<name>{}</name>\n", xml_escape(&name)));
            if let Some(d) = &p.desc {
                k.push_str(&format!("<description>{}</description>\n", xml_escape(d)));
            }
            k.push_str("<styleUrl>#waypoint</styleUrl>\n");
            if p.ele.is_some() || p.time.is_some() || p.sym.is_some() {
                k.push_str("<ExtendedData>\n");
                if let Some(e) = p.ele {
                    k.push_str(&format!(
                        "<Data name=\"Elevation (m)\"><value>{:.1}</value></Data>\n",
                        e
                    ));
                }
                if let Some(t) = &p.time {
                    k.push_str(&format!(
                        "<Data name=\"Time\"><value>{}</value></Data>\n",
                        xml_escape(t)
                    ));
                }
                if let Some(s) = &p.sym {
                    k.push_str(&format!(
                        "<Data name=\"Symbol\"><value>{}</value></Data>\n",
                        xml_escape(s)
                    ));
                }
                k.push_str("</ExtendedData>\n");
            }
            k.push_str(&format!(
                "<Point><coordinates>{}</coordinates></Point>\n",
                coord(p)
            ));
            k.push_str("</Placemark>\n");
        }
        k.push_str("</Folder>\n");
    }

    if !data.routes.is_empty() {
        k.push_str("<Folder>\n<name>Routes</name>\n");
        for (i, r) in data.routes.iter().enumerate() {
            let name = r.name.clone().unwrap_or_else(|| format!("Route {}", i + 1));
            k.push_str("<Placemark>\n");
            k.push_str(&format!("<name>{}</name>\n", xml_escape(&name)));
            k.push_str("<styleUrl>#routeline</styleUrl>\n");
            k.push_str("<LineString><tessellate>1</tessellate><coordinates>\n");
            for p in &r.points {
                k.push_str(&coord(p));
                k.push('\n');
            }
            k.push_str("</coordinates></LineString>\n</Placemark>\n");
        }
        k.push_str("</Folder>\n");
    }

    if !data.tracks.is_empty() {
        k.push_str("<Folder>\n<name>Tracks</name>\n");
        for (i, t) in data.tracks.iter().enumerate() {
            let base = t.name.clone().unwrap_or_else(|| format!("Track {}", i + 1));
            for (j, seg) in t.segments.iter().enumerate() {
                let name = if t.segments.len() > 1 {
                    format!("{} (segment {})", base, j + 1)
                } else {
                    base.clone()
                };
                k.push_str("<Placemark>\n");
                k.push_str(&format!("<name>{}</name>\n", xml_escape(&name)));
                k.push_str("<styleUrl>#trackline</styleUrl>\n");
                k.push_str("<LineString><tessellate>1</tessellate><coordinates>\n");
                for p in seg {
                    k.push_str(&coord(p));
                    k.push('\n');
                }
                k.push_str("</coordinates></LineString>\n</Placemark>\n");
            }
        }
        k.push_str("</Folder>\n");
    }

    k.push_str("</Document>\n</kml>\n");
    k
}

pub fn to_kmz(data: &GpxData, doc_name: &str) -> Result<Vec<u8>, String> {
    let kml = to_kml(data, doc_name);
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("doc.kml", options)
            .map_err(|e| format!("Could not create KMZ file: {e}"))?;
        zip.write_all(kml.as_bytes())
            .map_err(|e| format!("Could not create KMZ file: {e}"))?;
        zip.finish()
            .map_err(|e| format!("Could not create KMZ file: {e}"))?;
    }
    Ok(cursor.into_inner())
}

// ---------------------------------------------------------------------------
// XLSX writing
// ---------------------------------------------------------------------------

pub fn to_xlsx(data: &GpxData) -> Result<Vec<u8>, String> {
    use rust_xlsxwriter::{Format, Workbook};

    let mut wb = Workbook::new();
    let header = Format::new().set_bold().set_background_color(0xD9E2F3);
    let coord_fmt = Format::new().set_num_format("0.000000");
    let ele_fmt = Format::new().set_num_format("0.0");

    // --- Waypoints ---
    {
        let ws = wb.add_worksheet();
        ws.set_name("Waypoints").map_err(xlsx_err)?;
        let headers = [
            "Name",
            "Latitude",
            "Longitude",
            "Elevation (m)",
            "Time",
            "Description",
        ];
        for (c, h) in headers.iter().enumerate() {
            ws.write_string_with_format(0, c as u16, *h, &header)
                .map_err(xlsx_err)?;
        }
        for (i, p) in data.waypoints.iter().enumerate() {
            let r = (i + 1) as u32;
            let name = p
                .name
                .clone()
                .unwrap_or_else(|| format!("Waypoint {}", i + 1));
            ws.write_string(r, 0, &name).map_err(xlsx_err)?;
            ws.write_number_with_format(r, 1, p.lat, &coord_fmt)
                .map_err(xlsx_err)?;
            ws.write_number_with_format(r, 2, p.lon, &coord_fmt)
                .map_err(xlsx_err)?;
            if let Some(e) = p.ele {
                ws.write_number_with_format(r, 3, e, &ele_fmt)
                    .map_err(xlsx_err)?;
            }
            if let Some(t) = &p.time {
                ws.write_string(r, 4, t).map_err(xlsx_err)?;
            }
            if let Some(d) = &p.desc {
                ws.write_string(r, 5, d).map_err(xlsx_err)?;
            }
        }
        ws.set_column_width(0, 28).map_err(xlsx_err)?;
        ws.set_column_width(1, 16).map_err(xlsx_err)?;
        ws.set_column_width(2, 16).map_err(xlsx_err)?;
        ws.set_column_width(3, 15).map_err(xlsx_err)?;
        ws.set_column_width(4, 24).map_err(xlsx_err)?;
        ws.set_column_width(5, 40).map_err(xlsx_err)?;
        ws.set_freeze_panes(1, 0).map_err(xlsx_err)?;
        ws.autofilter(0, 0, data.waypoints.len() as u32, 5)
            .map_err(xlsx_err)?;
    }

    // --- Track Points ---
    {
        let ws = wb.add_worksheet();
        ws.set_name("Track Points").map_err(xlsx_err)?;
        let headers = [
            "Track",
            "Segment",
            "Point #",
            "Latitude",
            "Longitude",
            "Elevation (m)",
            "Time",
        ];
        for (c, h) in headers.iter().enumerate() {
            ws.write_string_with_format(0, c as u16, *h, &header)
                .map_err(xlsx_err)?;
        }
        let mut r: u32 = 1;
        for (i, t) in data.tracks.iter().enumerate() {
            let tname = t.name.clone().unwrap_or_else(|| format!("Track {}", i + 1));
            for (j, seg) in t.segments.iter().enumerate() {
                for (n, p) in seg.iter().enumerate() {
                    ws.write_string(r, 0, &tname).map_err(xlsx_err)?;
                    ws.write_number(r, 1, (j + 1) as f64).map_err(xlsx_err)?;
                    ws.write_number(r, 2, (n + 1) as f64).map_err(xlsx_err)?;
                    ws.write_number_with_format(r, 3, p.lat, &coord_fmt)
                        .map_err(xlsx_err)?;
                    ws.write_number_with_format(r, 4, p.lon, &coord_fmt)
                        .map_err(xlsx_err)?;
                    if let Some(e) = p.ele {
                        ws.write_number_with_format(r, 5, e, &ele_fmt)
                            .map_err(xlsx_err)?;
                    }
                    if let Some(t) = &p.time {
                        ws.write_string(r, 6, t).map_err(xlsx_err)?;
                    }
                    r += 1;
                }
            }
        }
        // Route points appended after track points, labelled by route name.
        for (i, route) in data.routes.iter().enumerate() {
            let rname = route
                .name
                .clone()
                .unwrap_or_else(|| format!("Route {}", i + 1));
            for (n, p) in route.points.iter().enumerate() {
                ws.write_string(r, 0, &format!("{rname} (route)"))
                    .map_err(xlsx_err)?;
                ws.write_number(r, 1, 1.0).map_err(xlsx_err)?;
                ws.write_number(r, 2, (n + 1) as f64).map_err(xlsx_err)?;
                ws.write_number_with_format(r, 3, p.lat, &coord_fmt)
                    .map_err(xlsx_err)?;
                ws.write_number_with_format(r, 4, p.lon, &coord_fmt)
                    .map_err(xlsx_err)?;
                if let Some(e) = p.ele {
                    ws.write_number_with_format(r, 5, e, &ele_fmt)
                        .map_err(xlsx_err)?;
                }
                if let Some(t) = &p.time {
                    ws.write_string(r, 6, t).map_err(xlsx_err)?;
                }
                r += 1;
            }
        }
        ws.set_column_width(0, 28).map_err(xlsx_err)?;
        ws.set_column_width(1, 10).map_err(xlsx_err)?;
        ws.set_column_width(2, 10).map_err(xlsx_err)?;
        ws.set_column_width(3, 16).map_err(xlsx_err)?;
        ws.set_column_width(4, 16).map_err(xlsx_err)?;
        ws.set_column_width(5, 15).map_err(xlsx_err)?;
        ws.set_column_width(6, 24).map_err(xlsx_err)?;
        ws.set_freeze_panes(1, 0).map_err(xlsx_err)?;
    }

    // --- Summary ---
    {
        let s = data.summary();
        let ws = wb.add_worksheet();
        ws.set_name("Summary").map_err(xlsx_err)?;
        ws.write_string_with_format(0, 0, "Metric", &header)
            .map_err(xlsx_err)?;
        ws.write_string_with_format(0, 1, "Value", &header)
            .map_err(xlsx_err)?;
        let rows: Vec<(&str, Option<f64>, &str)> = vec![
            ("Waypoints", Some(s.waypoints as f64), "0"),
            ("Routes", Some(s.routes as f64), "0"),
            ("Route points", Some(s.route_points as f64), "0"),
            ("Tracks", Some(s.tracks as f64), "0"),
            ("Track points", Some(s.track_points as f64), "0"),
            (
                "Total track distance (km)",
                Some(s.track_distance_km),
                "0.000",
            ),
            ("Minimum elevation (m)", s.ele_min, "0.0"),
            ("Maximum elevation (m)", s.ele_max, "0.0"),
        ];
        for (i, (label, value, fmt)) in rows.iter().enumerate() {
            let r = (i + 1) as u32;
            ws.write_string(r, 0, *label).map_err(xlsx_err)?;
            if let Some(v) = value {
                let f = Format::new().set_num_format(*fmt);
                ws.write_number_with_format(r, 1, *v, &f).map_err(xlsx_err)?;
            } else {
                ws.write_string(r, 1, "—").map_err(xlsx_err)?;
            }
        }
        ws.set_column_width(0, 30).map_err(xlsx_err)?;
        ws.set_column_width(1, 18).map_err(xlsx_err)?;
        ws.set_freeze_panes(1, 0).map_err(xlsx_err)?;
    }

    wb.save_to_buffer().map_err(xlsx_err)
}

fn xlsx_err(e: rust_xlsxwriter::XlsxError) -> String {
    format!("Could not create Excel file: {e}")
}

/// Convenience: parse + convert in one call. `format` is "kml" | "kmz" | "xlsx".
pub fn convert(input: &[u8], format: &str, base_name: &str) -> Result<Vec<u8>, String> {
    let data = parse_gpx(input)?;
    match format {
        "kml" => Ok(to_kml(&data, base_name).into_bytes()),
        "kmz" => to_kmz(&data, base_name),
        "xlsx" => to_xlsx(&data),
        other => Err(format!("Unsupported output format: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="Garmin Oregon 650" xmlns="http://www.topografix.com/GPX/1/1">
  <metadata><name>Survey &amp; poles</name></metadata>
  <wpt lat="-6.9404420" lon="109.1198150">
    <ele>12.5</ele><time>2026-12-24T02:15:00Z</time>
    <name>Pole &lt;P001&gt;</name><desc>Existing pole, good condition</desc>
    <sym>Pin, Blue</sym>
    <extensions><gpxtpx:TrackPointExtension xmlns:gpxtpx="http://www.garmin.com/xmlschemas/TrackPointExtension/v1"><gpxtpx:hr>80</gpxtpx:hr></gpxtpx:TrackPointExtension></extensions>
  </wpt>
  <wpt lat="-6.9410000" lon="109.1205000"><name>FAT-01</name></wpt>
  <rte><name>Planned route</name>
    <rtept lat="-6.9404420" lon="109.1198150"><name>Start</name></rtept>
    <rtept lat="-6.9410000" lon="109.1205000"/>
  </rte>
  <trk><name>Morning survey</name><trkseg>
    <trkpt lat="-6.9404420" lon="109.1198150"><ele>12.0</ele><time>2026-12-24T02:15:00Z</time></trkpt>
    <trkpt lat="-6.9408000" lon="109.1201000"><ele>15.5</ele><time>2026-12-24T02:16:00Z</time></trkpt>
    <trkpt lat="-6.9410000" lon="109.1205000"><ele>11.0</ele><time>2026-12-24T02:17:00Z</time></trkpt>
  </trkseg></trk>
</gpx>"#;

    #[test]
    fn parses_waypoints_routes_tracks() {
        let d = parse_gpx(SAMPLE.as_bytes()).unwrap();
        assert_eq!(d.waypoints.len(), 2);
        assert_eq!(d.waypoints[0].name.as_deref(), Some("Pole <P001>"));
        assert_eq!(d.waypoints[0].ele, Some(12.5));
        assert_eq!(d.waypoints[0].sym.as_deref(), Some("Pin, Blue"));
        assert_eq!(d.routes.len(), 1);
        assert_eq!(d.routes[0].points.len(), 2);
        assert_eq!(d.tracks.len(), 1);
        assert_eq!(d.tracks[0].point_count(), 3);
        let s = d.summary();
        assert!(s.track_distance_km > 0.05 && s.track_distance_km < 0.2);
        assert_eq!(s.ele_min, Some(11.0));
        assert_eq!(s.ele_max, Some(15.5));
    }

    #[test]
    fn kml_contains_escaped_names_and_coords() {
        let d = parse_gpx(SAMPLE.as_bytes()).unwrap();
        let kml = to_kml(&d, "survey");
        assert!(kml.contains("Pole &lt;P001&gt;"));
        assert!(kml.contains("109.1198150,-6.9404420,12.5"));
        assert!(kml.contains("<name>Waypoints</name>"));
        assert!(kml.contains("<name>Tracks</name>"));
        // KML must be well-formed XML.
        let mut r = Reader::from_reader(kml.as_bytes());
        let mut buf = Vec::new();
        loop {
            match r.read_event_into(&mut buf) {
                Ok(Event::Eof) => break,
                Ok(_) => {}
                Err(e) => panic!("KML not well-formed: {e}"),
            }
            buf.clear();
        }
    }

    #[test]
    fn kmz_contains_valid_doc_kml() {
        let d = parse_gpx(SAMPLE.as_bytes()).unwrap();
        let kmz = to_kmz(&d, "survey").unwrap();
        assert_eq!(&kmz[0..2], b"PK");
        let mut zip = zip::ZipArchive::new(Cursor::new(kmz)).unwrap();
        assert_eq!(zip.len(), 1);
        let mut f = zip.by_name("doc.kml").unwrap();
        let mut s = String::new();
        f.read_to_string(&mut s).unwrap();
        assert!(s.contains("<kml"));
        assert!(s.contains("FAT-01"));
    }

    #[test]
    fn xlsx_is_a_zip_with_sheets() {
        let d = parse_gpx(SAMPLE.as_bytes()).unwrap();
        let xlsx = to_xlsx(&d).unwrap();
        assert_eq!(&xlsx[0..2], b"PK");
        let mut zip = zip::ZipArchive::new(Cursor::new(xlsx)).unwrap();
        let names: Vec<String> = zip.file_names().map(|s| s.to_string()).collect();
        assert!(names.iter().any(|n| n == "xl/workbook.xml"), "{names:?}");
        let mut wb = String::new();
        zip.by_name("xl/workbook.xml")
            .unwrap()
            .read_to_string(&mut wb)
            .unwrap();
        assert!(wb.contains("Waypoints"), "{wb}");
        assert!(wb.contains("Track Points"), "{wb}");
        assert!(wb.contains("Summary"), "{wb}");
    }

    #[test]
    fn rejects_non_gpx_and_empty() {
        assert!(parse_gpx(b"").is_err());
        assert!(parse_gpx(b"<html><body>hi</body></html>").is_err());
        assert!(parse_gpx(b"not xml at all").is_err());
        assert!(parse_gpx(br#"<gpx version="1.1"></gpx>"#).is_err());
    }

    #[test]
    fn large_track_parses() {
        let mut g = String::from(
            r#"<gpx version="1.1" xmlns="http://www.topografix.com/GPX/1/1"><trk><name>Big</name><trkseg>"#,
        );
        for i in 0..20_000 {
            g.push_str(&format!(
                r#"<trkpt lat="{:.6}" lon="{:.6}"><ele>{}</ele></trkpt>"#,
                -6.94 + (i as f64) * 0.00001,
                109.12 + (i as f64) * 0.00001,
                i % 50
            ));
        }
        g.push_str("</trkseg></trk></gpx>");
        let d = parse_gpx(g.as_bytes()).unwrap();
        assert_eq!(d.tracks[0].point_count(), 20_000);
        assert!(to_kmz(&d, "big").unwrap().len() > 1000);
        assert!(to_xlsx(&d).unwrap().len() > 1000);
    }
}
