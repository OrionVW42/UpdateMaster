//! Is there a newer NVIDIA driver? Asks NVIDIA's own public driver lookup (the one nvidia.com's driver search
//! uses). Nothing is downloaded or installed here: the NVIDIA App does that.
use crate::win;

#[derive(Clone, Debug)]
pub struct Latest {
    pub version: String,
    pub date: String,
    pub name: String,
    pub details: String,
}

fn allow(u: &str) -> bool {
    u.starts_with("https://www.nvidia.com/") || u.starts_with("https://gfwsl.geforce.com/")
}

fn get(url: &str) -> Result<String, String> {
    let b = win::https_get(url, None, 4 << 20, &allow)?;
    Ok(String::from_utf8_lossy(&b).to_string())
}

fn url_decode(s: &str) -> String {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// NVIDIA's product id for a graphics card name, from their product list: (series id, product id).
pub fn product_ids(list_xml: &str, gpu: &str) -> Option<(String, String)> {
    let want = gpu.trim().trim_start_matches("NVIDIA ").to_lowercase();
    let re = regex_lite::Regex::new(r#"<LookupValue ParentID="(\d+)"[^>]*>\s*<Name>([^<]*)</Name>\s*<Value>(\d+)</Value>"#).ok()?;
    for c in re.captures_iter(list_xml) {
        if c[2].trim().to_lowercase() == want {
            return Some((c[1].to_string(), c[3].to_string()));
        }
    }
    None
}

fn json_field(j: &str, key: &str) -> Option<String> {
    let re = regex_lite::Regex::new(&format!(r#""{key}"\s*:\s*"([^"]*)""#)).ok()?;
    re.captures(j).map(|c| c[1].replace("\\/", "/"))
}

/// Newest Game Ready driver NVIDIA offers for this card on this Windows.
pub fn latest(gpu: &str, windows11: bool) -> Result<Latest, String> {
    let list = get("https://www.nvidia.com/Download/API/lookupValueSearch.aspx?TypeID=3")?;
    let (psid, pfid) = product_ids(&list, gpu).ok_or_else(|| format!("NVIDIA's driver list doesn't name \"{gpu}\""))?;
    for os in if windows11 { ["135", "57"] } else { ["57", "135"] } {
        let url = format!(
            "https://gfwsl.geforce.com/services_toolkit/services/com/nvidia/services/AjaxDriverService.php?func=DriverManualLookup&psid={psid}&pfid={pfid}&osID={os}&languageCode=1033&isWHQL=1&dch=1&upCRD=0&sort1=0&numberOfResults=1"
        );
        let Ok(j) = get(&url) else { continue };
        if let Some(version) = json_field(&j, "Version") {
            return Ok(Latest {
                version,
                date: json_field(&j, "ReleaseDateTime").unwrap_or_default(),
                name: url_decode(&json_field(&j, "Name").unwrap_or_default()),
                details: json_field(&j, "DetailsURL").unwrap_or_default(),
            });
        }
    }
    Err("NVIDIA's driver lookup didn't answer".into())
}

/// Compares versions like 621.40 and 621.47.
pub fn newer(a: &str, than: &str) -> bool {
    let p = |s: &str| s.split('.').map(|x| x.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    p(a) > p(than)
}
