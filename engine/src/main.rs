//! StackScope: conservative, static stack layouts from GNU readelf output.
//! No target execution, network requests, or third-party Rust dependencies.
use std::collections::{BTreeMap, HashMap};
use std::env;
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{self, Command};

#[derive(Debug, Default)]
struct Die {
    id: u64,
    tag: String,
    parent: Option<usize>,
    cu: usize,
    attrs: HashMap<String, String>,
    children: Vec<usize>,
}
impl Die {
    fn attr(&self, k: &str) -> Option<&str> { self.attrs.get(k).map(String::as_str) }
}
#[derive(Default)]
struct DebugInfo { dies: Vec<Die>, by_id: HashMap<u64, usize> }

fn hex(s: &str) -> Option<u64> { u64::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok() }
fn unsigned(s: &str) -> Option<u64> {
    let t = s.split_whitespace().next()?;
    if t.starts_with("0x") { hex(t) } else { t.parse().ok() }
}
// --wide includes the DWARF form in parentheses. Indirect strings and
// indexed addresses carry an additional metadata prefix, e.g. (offset: 0x5):.
fn attr_value(mut s: &str) -> &str {
    s = s.trim();
    if s.starts_with('(') {
        if let Some(i) = s.find(')') { s = s[i+1..].trim_start(); }
    }
    if s.starts_with("(offset:") || s.starts_with("(index:") {
        if let Some(i) = s.find("):") { s = s[i+2..].trim_start(); }
    }
    s
}
fn attr_num(s: &str) -> Option<u64> {
    let form = s.strip_prefix('(')?.split_once(')')?.0;
    if !matches!(form, "data1" | "data2" | "data4" | "data8" | "udata" | "sdata" | "implicit_const" | "addr" | "addrx" | "addrx1" | "addrx2" | "addrx3" | "addrx4") { return None; }
    unsigned(attr_value(s))
}
fn attr_ref(s: &str) -> Option<u64> {
    let i = s.find("<0x")?;
    let end = s[i+3..].find('>')? + i+3;
    hex(&s[i+3..end])
}
fn parse_die_header(s: &str) -> Option<(usize, u64, Option<&str>)> {
    let s = s.trim_start().strip_prefix('<')?;
    let (depth, rest) = s.split_once("><")?;
    let (id, tail) = rest.split_once(">:")?;
    if !tail.trim_start().starts_with("Abbrev Number:") { return None; }
    let tag = tail.find("(DW_TAG_").and_then(|i| {
        let t = &tail[i+1..]; Some(t.split_once(')')?.0)
    });
    Some((depth.parse().ok()?, hex(id)?, tag))
}
fn parse_info(s: &str) -> DebugInfo {
    let mut info = DebugInfo::default();
    let mut stack: Vec<usize> = Vec::new();
    let mut current: Option<usize> = None;
    for line in s.lines() {
        if let Some((depth, id, tag)) = parse_die_header(line) {
            stack.truncate(depth);
            current = None;
            if let Some(tag) = tag {
                if depth != stack.len() { continue; }
                let index = info.dies.len();
                let parent = stack.last().copied();
                let cu = parent.map(|p| info.dies[p].cu).unwrap_or(index);
                info.dies.push(Die { id, tag: tag.into(), parent, cu, ..Die::default() });
                if let Some(p) = parent { info.dies[p].children.push(index); }
                info.by_id.insert(id, index);
                stack.push(index);
                current = Some(index);
            }
        } else if let Some(index) = current {
            if let Some((_, rest)) = line.trim_start().split_once('>') {
                if let Some((key, value)) = rest.trim_start().split_once(':') {
                    let key = key.trim();
                    if key.starts_with("DW_AT_") {
                        info.dies[index].attrs.insert(key.into(), value.trim().into());
                    }
                }
            }
        }
    }
    info
}
fn name<'a>(info: &'a DebugInfo, i: usize, depth: usize) -> Option<&'a str> {
    if depth > 12 { return None; }
    let d = &info.dies[i];
    if let Some(n) = d.attr("DW_AT_name") { return Some(attr_value(n)); }
    for k in ["DW_AT_abstract_origin", "DW_AT_specification"] {
        if let Some(j) = d.attr(k).and_then(attr_ref).and_then(|r| info.by_id.get(&r)) {
            if let Some(n) = name(info, *j, depth+1) { return Some(n); }
        }
    }
    None
}
fn inherited<'a>(info: &'a DebugInfo, i: usize, k: &str, depth: usize) -> Option<&'a str> {
    if depth > 12 { return None; }
    let d = &info.dies[i];
    if let Some(v) = d.attr(k) { return Some(v); }
    for origin in ["DW_AT_abstract_origin", "DW_AT_specification"] {
        if let Some(j) = d.attr(origin).and_then(attr_ref).and_then(|r| info.by_id.get(&r)) {
            if let Some(v) = inherited(info, *j, k, depth+1) { return Some(v); }
        }
    }
    None
}
fn type_index(info: &DebugInfo, i: usize) -> Option<usize> {
    let id = attr_ref(inherited(info, i, "DW_AT_type", 0)?)?;
    info.by_id.get(&id).copied()
}
fn range(d: &Die) -> Option<(u64, u64)> {
    let low = attr_num(d.attr("DW_AT_low_pc")?)?;
    let high_attr = d.attr("DW_AT_high_pc")?;
    let value = attr_num(high_attr)?;
    let high = if high_attr.starts_with("(addr") { value } else { low.checked_add(value)? };
    if high > low { Some((low, high)) } else { None }
}
fn normalized(p: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for part in p.components() {
        match part {
            Component::CurDir => (),
            Component::ParentDir if result.file_name().is_some() && result.file_name().unwrap() != ".." => { result.pop(); },
            _ => result.push(part.as_os_str()),
        }
    }
    result
}
fn cu_path(info: &DebugInfo, i: usize) -> String {
    let cu = &info.dies[info.dies[i].cu];
    let path = PathBuf::from(cu.attr("DW_AT_name").map(attr_value).unwrap_or(""));
    let path = if path.is_absolute() { path } else {
        Path::new(cu.attr("DW_AT_comp_dir").map(attr_value).unwrap_or("")).join(path)
    };
    normalized(&path).to_string_lossy().into_owned()
}
fn type_size(info: &DebugInfo, i: usize, depth: usize) -> Option<u64> {
    if depth > 24 { return None; }
    let d = &info.dies[i];
    if let Some(raw) = d.attr("DW_AT_byte_size") { return attr_num(raw); }
    match d.tag.as_str() {
        "DW_TAG_pointer_type" | "DW_TAG_reference_type" | "DW_TAG_rvalue_reference_type" => Some(8), // ELF x86-64 only
        "DW_TAG_typedef" | "DW_TAG_const_type" | "DW_TAG_volatile_type" | "DW_TAG_restrict_type" | "DW_TAG_atomic_type" => type_size(info, type_index(info, i)?, depth+1),
        "DW_TAG_array_type" => {
            let mut size = type_size(info, type_index(info, i)?, depth+1)?;
            let mut dimensions = 0;
            for &j in &d.children {
                let sub = &info.dies[j];
                if sub.tag != "DW_TAG_subrange_type" { continue; }
                dimensions += 1;
                let count = if let Some(n) = sub.attr("DW_AT_count").and_then(attr_num) { n } else {
                    let upper = sub.attr("DW_AT_upper_bound").and_then(attr_num)?;
                    let lower = match sub.attr("DW_AT_lower_bound") { Some(v) => attr_num(v)?, None => 0 };
                    upper.checked_sub(lower)?.checked_add(1)?
                };
                size = size.checked_mul(count)?;
            }
            if dimensions == 0 { None } else { Some(size) }
        }
        _ => None,
    }
}
fn type_name(info: &DebugInfo, i: usize, depth: usize) -> String {
    if depth > 16 { return "?".into(); }
    let d = &info.dies[i];
    if let Some(n) = name(info, i, 0) { return n.into(); }
    let child = type_index(info, i).map(|j| type_name(info, j, depth+1)).unwrap_or_else(|| "?".into());
    match d.tag.as_str() {
        "DW_TAG_pointer_type" => format!("{}*", child),
        "DW_TAG_reference_type" => format!("{}&", child),
        "DW_TAG_array_type" => {
            let mut dimensions = String::new();
            for &j in &d.children {
                let sub = &info.dies[j];
                if sub.tag != "DW_TAG_subrange_type" { continue; }
                let count = sub.attr("DW_AT_count").and_then(attr_num).or_else(|| {
                    let upper = sub.attr("DW_AT_upper_bound").and_then(attr_num)?;
                    let lower = match sub.attr("DW_AT_lower_bound") { Some(v) => attr_num(v)?, None => 0 };
                    upper.checked_sub(lower)?.checked_add(1)
                });
                dimensions.push_str(&format!("[{}]", count.map(|n| n.to_string()).unwrap_or_default()));
            }
            format!("{}{}", child, dimensions)
        }
        "DW_TAG_const_type" => format!("const {}", child),
        "DW_TAG_structure_type" => "anonymous struct".into(),
        "DW_TAG_union_type" => "anonymous union".into(),
        _ => child,
    }
}
// Only one simple DWARF operation is accepted. Composite expressions and
// location lists are intentionally not evaluated.
fn operation(s: &str) -> Option<&str> {
    if !(s.starts_with("(exprloc)") || s.starts_with("(block)") || s.starts_with("(block1)") || s.starts_with("(block2)") || s.starts_with("(block4)")) { return None; }
    let start = s.find("(DW_OP_")? + 1;
    let op = s[start..].strip_suffix(')')?;
    if op.contains(';') || op.matches("DW_OP_").count() != 1 { return None; }
    Some(op.trim())
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct Address { base: String, offset: i64 }
fn addr(base: &str, offset: i64) -> Address { Address { base: base.into(), offset } }
fn register(op: &str) -> Option<&'static str> {
    let reg = op.strip_prefix("DW_OP_reg")?.split_whitespace().next()?;
    match reg { "6" => Some("rbp"), "7" => Some("rsp"), _ => None }
}
fn breg(op: &str) -> Option<Address> {
    let rest = op.strip_prefix("DW_OP_breg")?;
    let number = rest.split(|c: char| !c.is_ascii_digit()).next()?;
    let base = match number { "6" => "rbp", "7" => "rsp", _ => return None };
    let offset = rest.rsplit_once(':')?.1.trim().parse().ok()?;
    Some(addr(base, offset))
}
fn frame_base(s: &str) -> Option<Address> {
    let op = operation(s)?;
    if op == "DW_OP_call_frame_cfa" { Some(addr("cfa", 0)) }
    else if let Some(r) = register(op) { Some(addr(r, 0)) }
    else { breg(op) }
}
fn variable_address(s: &str, base: Option<&Address>) -> Option<Address> {
    let op = operation(s)?;
    if let Some(off) = op.strip_prefix("DW_OP_fbreg:") {
        let n: i64 = off.trim().parse().ok()?;
        let base = base?;
        Some(addr(&base.base, base.offset.checked_add(n)?))
    } else { breg(op) }
}
#[derive(Debug, Clone)]
struct Row { pc: u64, cfa: Option<Address>, slots: Vec<(String, i64)> }
#[derive(Debug, Default)]
struct Fde { start: u64, end: u64, rows: Vec<Row> }
fn cfa_rule(s: &str) -> Option<Address> {
    for base in ["rbp", "rsp"] {
        if let Some(n) = s.strip_prefix(base) {
            return Some(addr(base, if n.is_empty() { 0 } else { n.parse().ok()? }));
        }
    }
    None
}
fn parse_cfi(s: &str) -> Vec<Fde> {
    let mut result: Vec<Fde> = Vec::new();
    let mut active = None;
    let mut columns: Vec<&str> = Vec::new();
    for line in s.lines() {
        if line.contains(" CIE ") || line.contains("ZERO terminator") { active = None; columns.clear(); continue; }
        if line.contains(" FDE ") {
            active = None;
            columns.clear();
            if let Some((start, end)) = line.split("pc=").nth(1).and_then(|r| r.split_whitespace().next()).and_then(|r| r.split_once("..")) {
                if let (Some(start), Some(end)) = (hex(start), hex(end)) {
                    result.push(Fde { start, end, rows: Vec::new() });
                    active = Some(result.len()-1);
                }
            }
            continue;
        }
        let Some(i) = active else { continue };
        let parts: Vec<_> = line.split_whitespace().collect();
        if parts.first() == Some(&"LOC") { columns = parts; continue; }
        if columns.len() < 2 || parts.len() != columns.len() { continue; }
        let Some(pc) = hex(parts[0]) else { continue };
        if pc < result[i].start || pc >= result[i].end { continue; }
        let mut slots = Vec::new();
        for (reg, rule) in columns.iter().skip(2).zip(parts.iter().skip(2)) {
            // c-N denotes a memory location at CFA-N, unlike v-N or a register rule.
            if let Some(n) = rule.strip_prefix('c').and_then(|r| r.parse::<i64>().ok()) {
                if *reg == "ra" { slots.push(("Return address (CFI)".into(), n)); }
                else if ["rbp", "rbx", "r12", "r13", "r14", "r15", "rsi", "rdi"].contains(reg) {
                    slots.push((format!("Saved {} (CFI)", reg), n));
                }
            }
        }
        result[i].rows.push(Row { pc, cfa: cfa_rule(parts[1]), slots });
    }
    result
}
fn choose_row<'a>(fdes: &'a [Fde], low: u64, high: u64, pc: Option<u64>) -> Option<(&'a Row, u64, u64)> {
    let mut best: Option<(&Row, u64, u64)> = None;
    for fde in fdes {
        if fde.start >= high || fde.end <= low { continue; }
        for (i, row) in fde.rows.iter().enumerate() {
            let start = row.pc.max(low);
            let end = fde.rows.get(i+1).map(|r| r.pc).unwrap_or(fde.end).min(high);
            if end <= start { continue; }
            if let Some(pc) = pc {
                if start <= pc && pc < end { return Some((row, start, end)); }
            } else if best.map(|(b, s, e)| (row.cfa.is_some(), end-start) > (b.cfa.is_some(), e-s)).unwrap_or(true) {
                best = Some((row, start, end));
            }
        }
    }
    best
}
fn as_cfa(a: &Address, cfa: Option<&Address>) -> Option<i64> {
    if a.base == "cfa" { Some(a.offset) } else {
        let cfa = cfa?;
        if a.base == cfa.base { a.offset.checked_sub(cfa.offset) } else { None }
    }
}
fn as_register(a: &Address, target: &str, cfa: Option<&Address>) -> Option<i64> {
    if a.base == target { return Some(a.offset); }
    let cfa = cfa?;
    if cfa.base != target { return None; }
    as_cfa(a, Some(cfa))?.checked_add(cfa.offset)
}
fn json(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""), '\\' => out.push_str("\\\\"), '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"), '\t' => out.push_str("\\t"),
            c if c < '\u{20}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"'); out
}
fn num<T: ToString>(n: Option<T>) -> String { n.map(|v| v.to_string()).unwrap_or_else(|| "null".into()) }
fn address_json(a: Option<&Address>) -> String {
    a.map(|a| format!("{{\"base\":{},\"offset\":{}}}", json(&a.base), a.offset)).unwrap_or_else(|| "null".into())
}
fn pc_json(n: u64) -> String { json(&format!("0x{:x}", n)) }
fn optional_str(s: Option<&str>) -> String { s.map(json).unwrap_or_else(|| "null".into()) }
fn check_elf(path: &Path) -> Result<(), String> {
    let mut h = [0u8; 20];
    File::open(path).and_then(|mut f| f.read_exact(&mut h)).map_err(|e| format!("Cannot read ELF: {}", e))?;
    if &h[..4] != b"\x7fELF" || h[4] != 2 || h[5] != 1 || h[18..20] != [62, 0] {
        return Err("Expected a little-endian x86-64 ELF executable or shared library (Linux).".into());
    }
    if !matches!(u16::from_le_bytes([h[16],h[17]]), 2 | 3) { return Err("Use a linked executable or shared library, not a .o file.".into()); }
    Ok(())
}
fn readelf(path: &Path, section: &str) -> Result<String, String> {
    let output = Command::new("readelf").env("LC_ALL", "C").env_remove("DEBUGINFOD_URLS").arg("--wide").arg("--debug-dump=no-follow-links")
        .arg(format!("--debug-dump={}", section)).arg("--").arg(path).output()
        .map_err(|e| format!("GNU readelf unavailable: {}. Install binutils.", e))?;
    if !output.status.success() { return Err(format!("readelf {} failed: {}", section, String::from_utf8_lossy(&output.stderr))); }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

// A source row is only attributed when its normalized path can be matched
// exactly to the active editor. Ambiguous basenames are not guessed.
fn source_rows(text: &str, source: &Path, info: &DebugInfo) -> Vec<(u64, u64)> {
    let wanted = normalized(source);
    let mut cu = PathBuf::new();
    let mut file_heading = PathBuf::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("CU: ") {
            cu = normalized(Path::new(rest.trim_end_matches(':')));
            if !cu.is_absolute() {
                let mut candidates: Vec<PathBuf> = info.dies.iter().enumerate()
                    .filter(|(_, d)| d.tag == "DW_TAG_compile_unit" && d.attr("DW_AT_name").map(|v| normalized(Path::new(attr_value(v))) == cu).unwrap_or(false))
                    .map(|(i, _)| PathBuf::from(cu_path(info, i))).collect();
                candidates.sort(); candidates.dedup();
                if candidates.len() == 1 { cu = candidates.remove(0); }
            }
            file_heading = cu.clone();
            continue;
        }
        if let Some(rest) = t.strip_suffix(':') {
            if !rest.starts_with("Contents of") && !rest.is_empty() {
                let p = Path::new(rest);
                file_heading = if p.is_absolute() { normalized(p) } else { normalized(&cu.parent().unwrap_or(Path::new("")).join(p)) };
            }
            continue;
        }
        let fields: Vec<&str> = t.split_whitespace().collect();
        let Some(a) = fields.iter().position(|v| v.starts_with("0x")) else { continue };
        if a < 2 { continue; }
        let (Ok(line_no), Some(pc)) = (fields[a-1].parse::<u64>(), hex(fields[a])) else { continue };
        let file = fields[..a-1].join(" ");
        let p = Path::new(&file);
        let resolved = if p.is_absolute() { normalized(p) }
            else if p.components().count() == 1 && file_heading.file_name() == p.file_name() { file_heading.clone() }
            else if p.components().count() > 1 { normalized(&cu.parent().unwrap_or(Path::new("")).join(p)) }
            else { continue }; // don't guess an unqualified included filename
        if resolved == wanted { out.push((pc, line_no)); }
    }
    out.sort_unstable(); out.dedup(); out
}
fn catalog(info: &DebugInfo, rows: &[(u64,u64)]) -> String {
    let mut out = Vec::new();
    for (i, d) in info.dies.iter().enumerate() {
        if d.tag != "DW_TAG_subprogram" { continue; }
        let Some((low, high)) = range(d) else { continue };
        let Some(n) = name(info, i, 0) else { continue };
        let mut lines: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        let start = rows.partition_point(|(pc,_)| *pc < low);
        for &(pc, line) in rows[start..].iter().take_while(|(pc,_)| *pc < high) {
            lines.entry(line).or_default().push(pc);
        }
        let matches = lines.into_iter().map(|(line, pcs)| format!("[{},{}]", line, pc_json(pcs[0]))).collect::<Vec<_>>().join(",");
        out.push(format!("{{\"id\":{},\"name\":{},\"sourceHint\":{},\"declLine\":{},\"low\":{},\"high\":{},\"matches\":[{}]}}",
            pc_json(d.id), json(n), json(&cu_path(info, i)), num(inherited(info, i, "DW_AT_decl_line", 0).and_then(attr_num)), pc_json(low), pc_json(high), matches));
    }
    format!("{{\"functions\":[{}]}}", out.join(","))
}
fn concrete_type(info: &DebugInfo, mut i: usize) -> Option<usize> {
    for _ in 0..24 {
        match info.dies[i].tag.as_str() {
            "DW_TAG_typedef" | "DW_TAG_const_type" | "DW_TAG_volatile_type" | "DW_TAG_restrict_type" => i = type_index(info,i)?,
            _ => return Some(i),
        }
    }
    None
}
fn members(info: &DebugInfo, ty: usize, parent: Option<&Address>, cfa: Option<&Address>, depth: usize, budget: &mut usize) -> String {
    if depth >= 3 || *budget == 0 { return "[]".into(); }
    let Some(ty) = concrete_type(info,ty) else { return "[]".into() };
    let d = &info.dies[ty];
    if !matches!(d.tag.as_str(), "DW_TAG_structure_type" | "DW_TAG_class_type" | "DW_TAG_union_type") { return "[]".into(); }
    let mut result = Vec::new();
    for &i in &d.children {
        if *budget == 0 { break; }
        let m = &info.dies[i];
        if m.tag != "DW_TAG_member" { continue; }
        // Static fields and bitfields are not represented as byte-sized stack members.
        if m.attr("DW_AT_bit_size").is_some() || m.attr("DW_AT_data_bit_offset").is_some() { continue; }
        let offset = match m.attr("DW_AT_data_member_location") {
            Some(v) => attr_num(v),
            None if d.tag == "DW_TAG_union_type" && m.attr("DW_AT_external").is_none() && m.attr("DW_AT_declaration").is_none() => Some(0),
            _ => None,
        };
        let Some(off) = offset else { continue };
        let Some(t) = type_index(info,i) else { continue };
        *budget -= 1;
        let address = parent.and_then(|p| Some(addr(&p.base,p.offset.checked_add(i64::try_from(off).ok()?)?)));
        let ca = address.as_ref().and_then(|a| as_cfa(a,cfa));
        let rb = address.as_ref().and_then(|a| as_register(a,"rbp",cfa));
        let rs = address.as_ref().and_then(|a| as_register(a,"rsp",cfa));
        let nested = members(info,t,address.as_ref(),cfa,depth+1,budget);
        result.push(format!("{{\"name\":{},\"type\":{},\"memberOffset\":{},\"size\":{},\"cfa\":{},\"rbp\":{},\"rsp\":{},\"address\":{},\"members\":{}}}",
            json(name(info,i,0).unwrap_or("<anonymous>")), json(&type_name(info,t,0)),off,num(type_size(info,t,0)),num(ca),num(rb),num(rs),address_json(address.as_ref()),nested));
    }
    format!("[{}]", result.join(","))
}
fn collect_vars(info: &DebugInfo, root: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut pending = info.dies[root].children.clone();
    while let Some(i) = pending.pop() {
        let d = &info.dies[i];
        match d.tag.as_str() {
            "DW_TAG_variable" | "DW_TAG_formal_parameter" => out.push(i),
            "DW_TAG_lexical_block" | "DW_TAG_try_block" | "DW_TAG_catch_block" => pending.extend(d.children.iter().copied()),
            _ => (), // no nested functions or inlined callee variables
        }
    }
    out.sort_unstable(); out
}
fn scope_status(info: &DebugInfo, i: usize, root: usize, pc: u64) -> &'static str {
    let mut cur = info.dies[i].parent;
    let mut uncertain = false;
    while let Some(j) = cur {
        if j == root { break; }
        let d = &info.dies[j];
        if let Some((start,end)) = range(d) {
            if pc < start || pc >= end { return "outside lexical range"; }
        } else { uncertain = true; }
        cur = d.parent;
    }
    if uncertain { "scope range unknown" } else { "function / lexical range" }
}
fn frame(info: &DebugInfo, fdes: &[Fde], id: u64, requested_pc: Option<u64>) -> Result<String, String> {
    let i = *info.by_id.get(&id).ok_or("Function DIE not found")?;
    let d = &info.dies[i];
    if d.tag != "DW_TAG_subprogram" { return Err("Not a function DIE".into()); }
    let (low, high) = range(d).ok_or("Function has no supported contiguous PC range")?;
    if let Some(pc) = requested_pc { if pc < low || pc >= high { return Err("PC outside function".into()); } }
    let chosen = choose_row(fdes,low,high,requested_pc);
    let representative = requested_pc.or_else(|| chosen.map(|(_,start,_)| start)).unwrap_or(low);
    let row = chosen.map(|(r,_,_)| r);
    let cfa = row.and_then(|r| r.cfa.as_ref());
    let base = d.attr("DW_AT_frame_base").and_then(frame_base);
    let mut vars = Vec::new();
    let mut budget = 500usize;
    for j in collect_vars(info,i) {
        let v = &info.dies[j];
        let n = name(info,j,0).unwrap_or("<unnamed>");
        let ty = type_index(info,j);
        let t = ty.map(|t| type_name(info,t,0)).unwrap_or_else(|| "?".into());
        let size = ty.and_then(|t| type_size(info,t,0));
        let location = v.attr("DW_AT_location"); // never inherit abstract storage
        let a = location.and_then(|l| variable_address(l,base.as_ref()));
        let c = a.as_ref().and_then(|a| as_cfa(a,cfa));
        let rbp = a.as_ref().and_then(|a| as_register(a,"rbp",cfa));
        let rsp = a.as_ref().and_then(|a| as_register(a,"rsp",cfa));
        let status = if a.is_some() { "stack-relative expression" }
            else if location.and_then(operation).map(|op| op.starts_with("DW_OP_reg")).unwrap_or(false) { "register (not a stack slot)" }
            else if location.is_none() && v.attr("DW_AT_const_value").is_some() { "constant / no stack slot" }
            else if location.is_none() { "no location in DWARF" }
            else { "unsupported or non-stack location" };
        let nested = ty.map(|t| members(info,t,a.as_ref(),cfa,0,&mut budget)).unwrap_or_else(|| "[]".into());
        vars.push(format!("{{\"id\":{},\"name\":{},\"type\":{},\"kind\":{},\"size\":{},\"line\":{},\"cfa\":{},\"rbp\":{},\"rsp\":{},\"address\":{},\"status\":{},\"scope\":{},\"location\":{},\"members\":{}}}",
            pc_json(v.id),json(n),json(&t),json(if v.tag=="DW_TAG_formal_parameter" {"parameter"} else {"local"}),num(size),num(inherited(info,j,"DW_AT_decl_line",0).and_then(attr_num)),num(c),num(rbp),num(rsp),address_json(a.as_ref()),json(status),json(scope_status(info,j,i,representative)),optional_str(location),nested));
    }
    let slots = row.map(|r| r.slots.iter().map(|(name,off)| {
        let a = addr("cfa",*off);
        format!("{{\"name\":{},\"kind\":\"saved\",\"size\":8,\"cfa\":{},\"rbp\":{},\"rsp\":{},\"address\":{}}}",json(name),off,num(as_register(&a,"rbp",cfa)),num(as_register(&a,"rsp",cfa)),address_json(Some(&a)))
    }).collect::<Vec<_>>().join(",")).unwrap_or_default();
    let coverage = chosen.map(|(_,start,end)| format!("[{},{}]",pc_json(start),pc_json(end))).unwrap_or_else(|| "null".into());
    Ok(format!("{{\"id\":{},\"name\":{},\"low\":{},\"high\":{},\"pc\":{},\"cfiRange\":{},\"cfaRule\":{},\"frameBase\":{},\"variables\":[{}],\"saved\":[{}],\"memberLimitReached\":{}}}",
        pc_json(d.id),json(name(info,i,0).unwrap_or("<anonymous>")),pc_json(low),pc_json(high),pc_json(representative),coverage,address_json(cfa),address_json(base.as_ref()),vars.join(","),slots,budget==0))
}
fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().map(String::as_str)==Some("--version") { println!("stackscope-engine 0.1.0"); return Ok(()); }
    if args.len()<2 { return Err("Usage: stackscope-engine catalog ELF [SOURCE] | frame ELF DIE_ID [PC]".into()); }
    let path = Path::new(&args[1]);
    check_elf(path)?;
    let info = parse_info(&readelf(path,"info")?);
    if info.dies.is_empty() { return Err("No supported DWARF debug information. Rebuild with -g and do not strip the executable.".into()); }
    match args[0].as_str() {
        "catalog" => {
            let rows = if let Some(src) = args.get(2) { source_rows(&readelf(path,"decodedline")?,Path::new(src),&info) } else { Vec::new() };
            println!("{}",catalog(&info,&rows));
        }
        "frame" => {
            let id = args.get(2).and_then(|s| hex(s)).ok_or("Expected hexadecimal function DIE ID")?;
            let pc = args.get(3).map(|s| hex(s).ok_or("Expected hexadecimal PC")).transpose()?;
            let cfi = parse_cfi(&readelf(path,"frames-interp")?);
            println!("{}",frame(&info,&cfi,id,pc)?);
        }
        _ => return Err("Unknown command".into()),
    }
    Ok(())
}
fn main() { if let Err(e) = run() { eprintln!("StackScope: {}", e); process::exit(1); } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn dwarf_expressions() {
        let c = frame_base("(exprloc) 1 byte block: 9c (DW_OP_call_frame_cfa)").unwrap();
        let a = variable_address("(exprloc) 2 byte block: 91 40 (DW_OP_fbreg: -64)",Some(&c)).unwrap();
        assert_eq!(a,addr("cfa",-64));
        assert_eq!(as_register(&a,"rbp",Some(&addr("rbp",16))),Some(-48));
        assert_eq!(as_register(&a,"rsp",Some(&addr("rbp",16))),None);
        assert!(variable_address("(exprloc) (DW_OP_fbreg: -4; DW_OP_deref)",Some(&c)).is_none());
        assert_eq!(frame_base("(exprloc) (DW_OP_reg6 (rbp))"),Some(addr("rbp",0)));
    }
    #[test] fn cfi_selection() {
        let fdes = parse_cfi("00000088 0000001c 0000005c FDE cie=00000030 pc=0000000000001149..00000000000011e9\n LOC CFA rbp ra\n0000000000001149 rsp+8 u c-8\n000000000000114a rsp+16 c-16 c-8\n000000000000114d rbp+16 c-16 c-8\n00000000000011e8 rsp+8 c-16 c-8\n");
        let (r,s,e)=choose_row(&fdes,0x1149,0x11e9,None).unwrap();
        assert_eq!((s,e),(0x114d,0x11e8));
        assert_eq!(r.cfa,Some(addr("rbp",16)));
        assert_eq!(r.slots.len(),2);
        assert_eq!(choose_row(&fdes,0x1149,0x11e9,Some(0x1149)).unwrap().0.slots.len(),1);
    }
    #[test] fn array_and_frame() {
        let text=" <0><c>: Abbrev Number: 1 (DW_TAG_compile_unit)\n <1><20>: Abbrev Number: 2 (DW_TAG_subprogram)\n <21> DW_AT_name : (string) sample\n <22> DW_AT_low_pc : (addr) 0x100\n <23> DW_AT_high_pc : (data4) 0x20\n <24> DW_AT_frame_base : (exprloc) (DW_OP_call_frame_cfa)\n <2><30>: Abbrev Number: 3 (DW_TAG_variable)\n <31> DW_AT_name : (string) bytes\n <32> DW_AT_type : (ref4) <0x40>\n <33> DW_AT_location : (exprloc) (DW_OP_fbreg: -64)\n <2><3f>: Abbrev Number: 0\n <1><40>: Abbrev Number: 4 (DW_TAG_array_type)\n <41> DW_AT_type : (ref4) <0x50>\n <2><42>: Abbrev Number: 5 (DW_TAG_subrange_type)\n <43> DW_AT_upper_bound : (data1) 39\n <2><44>: Abbrev Number: 0\n <1><50>: Abbrev Number: 6 (DW_TAG_base_type)\n <51> DW_AT_name : (string) char\n <52> DW_AT_byte_size : (data1) 1\n";
        let info=parse_info(text);
        assert_eq!(type_size(&info,*info.by_id.get(&0x40).unwrap(),0),Some(40));
        let result=frame(&info,&[],0x20,None).unwrap();
        assert!(result.contains("\"cfa\":-64"));
        assert!(result.contains("\"size\":40"));
        assert!(result.contains("char[40]"));
    }
    #[test] fn strict_source_matching() {
        let text="CU: /tmp/main.c:\nmain.c 4 0x1234 x\nother.c 4 0x1235 x\n/tmp/main.c 5 0x1236 x\n";
        assert_eq!(source_rows(text,Path::new("/tmp/main.c"),&DebugInfo::default()),vec![(0x1234,4),(0x1236,5)]);
        assert!(source_rows(text,Path::new("/elsewhere/main.c"),&DebugInfo::default()).is_empty());
    }
    #[test] fn json_escaping() { assert_eq!(json("a\"\n\\"),"\"a\\\"\\n\\\\\""); }
}
