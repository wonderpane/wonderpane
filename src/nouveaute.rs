// La version de ce programme et l'endroit où il est publié. La recherche et l'installation sont dans maj.rs.

/// Un essai de mise à jour compile plusieurs versions fictives du même code.
#[cfg(feature = "essai-maj")]
pub const VERSION: &str = match option_env!("WONDERPANE_VERSION_ESSAI") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};
#[cfg(not(feature = "essai-maj"))]
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Le dépôt GitHub public (« compte/dépôt »). La version privée n'y est pas liée.
pub const DEPOT: &str = if cfg!(feature = "perso") { "" } else { "wonderpane/wonderpane" };

/// « 1.2.3 » ou « v1.2.3 » (une suite en « -beta » est ignorée).
pub fn nombres(v: &str) -> Option<[u32; 3]> {
    let v = v.trim();
    let v = v.strip_prefix('v').unwrap_or(v).split('-').next()?;
    let mut n = v.split('.').map(|x| x.parse::<u32>().ok());
    let r = [n.next()??, n.next()??, n.next()??];
    n.next().is_none().then_some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_comparees() {
        assert!(nombres("v0.10.0") > nombres("0.9.9"));
        assert_eq!(nombres("v1.2.3-beta"), Some([1, 2, 3]));
        assert!(["", "1.2", "1.2.3.4", "a.b.c"].iter().all(|v| nombres(v).is_none()));
        assert!(nombres(VERSION).is_some());
    }
}
