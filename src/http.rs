// Repris d'un autre programme du même auteur, sans ses tests.
//! Client HTTPS minimal sur WinHTTP : une session réutilisée, une connexion gardée ouverte par hôte.
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

const MAX_BODY: usize = 1 << 20; // 1 Mo : garde-fou

/// Nombre de requêtes envoyées depuis le lancement (affiché dans « À propos »).
static REQUESTS: AtomicU64 = AtomicU64::new(0);

#[allow(dead_code)]
pub fn requests() -> u64 {
    REQUESTS.load(Ordering::Relaxed)
}

/// Connexion déclarée limitée ou facturée à l'usage dans Windows : espacer les lectures.
pub fn limitee() -> bool {
    use windows::Win32::NetworkManagement::IpHelper::GetNetworkConnectivityHint;
    use windows::Win32::Networking::WinSock::{NetworkConnectivityCostHintFixed, NetworkConnectivityCostHintVariable, NL_NETWORK_CONNECTIVITY_HINT};
    let mut h = NL_NETWORK_CONNECTIVITY_HINT::default();
    unsafe { GetNetworkConnectivityHint(&mut h).0 == 0 && (h.Roaming || [NetworkConnectivityCostHintFixed, NetworkConnectivityCostHintVariable].contains(&h.ConnectivityCost)) }
}

pub struct Response {
    pub status: u32,
    pub body: Vec<u8>,
}

/// Réunit une réponse morceau par morceau. Arrêtée avant de dépasser `max`, quoi qu'annonce le serveur.
fn corps(max: usize, mut arrive: impl FnMut() -> Result<usize, String>, mut lire: impl FnMut(&mut [u8]) -> Result<usize, String>) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    loop {
        let avail = arrive()?;
        if avail == 0 {
            return Ok(body);
        }
        let start = body.len();
        if avail > max - start {
            return Err("réponse trop volumineuse".into());
        }
        body.resize(start + avail, 0);
        let read = lire(&mut body[start..])?;
        body.truncate(start + read);
    }
}

/// Nom, port et chiffrement : toujours HTTPS. Seuls les essais de mise à jour parlent en clair, et à ce PC uniquement.
fn adresse(host: &str) -> (&str, u16, WINHTTP_OPEN_REQUEST_FLAGS) {
    #[cfg(any(test, feature = "essai-maj"))]
    if let Some(port) = host.strip_prefix("127.0.0.1:").and_then(|p| p.parse().ok()) {
        return ("127.0.0.1", port, WINHTTP_OPEN_REQUEST_FLAGS(0));
    }
    (host, INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_FLAG_SECURE)
}

pub struct Http {
    session: *mut c_void,
    connect: *mut c_void,
    host: String,
    /// Taille maximale d'une réponse.
    pub max: usize,
    /// Octets reçus, pour suivre un gros téléchargement.
    pub recus: Option<&'static AtomicU64>,
}

// Les handles WinHTTP sont utilisables depuis n'importe quel thread ; un seul thread s'en sert ici.
unsafe impl Send for Http {}

impl Http {
    pub fn new() -> Result<Http, String> {
        unsafe {
            let ua = w!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36");
            let session = WinHttpOpen(ua, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
            if session.is_null() {
                return Err("WinHTTP indisponible".into());
            }
            let _ = WinHttpSetTimeouts(session, 10_000, 10_000, 10_000, 15_000);
            Ok(Http { session, connect: std::ptr::null_mut(), host: String::new(), max: MAX_BODY, recus: None })
        }
    }

    fn close_connect(&mut self) {
        if !self.connect.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.connect);
            }
            self.connect = std::ptr::null_mut();
        }
    }

    pub fn get(&mut self, host: &str, path: &str) -> Result<Response, String> {
        let r = self.get_inner(host, path);
        if r.is_err() {
            self.close_connect(); // reconnexion propre au prochain essai
        }
        r
    }

    fn get_inner(&mut self, host: &str, path: &str) -> Result<Response, String> {
        let (nom, port, chiffrement) = adresse(host);
        unsafe {
            if self.connect.is_null() || self.host != host {
                self.close_connect();
                let h = HSTRING::from(nom);
                let c = WinHttpConnect(self.session, PCWSTR(h.as_ptr()), port, 0);
                if c.is_null() {
                    return Err("connexion impossible".into());
                }
                self.connect = c;
                self.host = host.to_string();
            }
            REQUESTS.fetch_add(1, Ordering::Relaxed);
            let p = HSTRING::from(path);
            let req = WinHttpOpenRequest(
                self.connect,
                w!("GET"),
                PCWSTR(p.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null_mut(),
                chiffrement,
            );
            if req.is_null() {
                return Err("requête impossible".into());
            }
            let result = (|| -> Result<Response, String> {
                let headers: Vec<u16> = "Accept: application/json".encode_utf16().collect();
                WinHttpSendRequest(req, Some(&headers), None, 0, 0, 0).map_err(|e| format!("envoi : {}", e.message()))?;
                WinHttpReceiveResponse(req, std::ptr::null_mut()).map_err(|e| format!("réponse : {}", e.message()))?;

                let mut status: u32 = 0;
                let mut len = std::mem::size_of::<u32>() as u32;
                WinHttpQueryHeaders(
                    req,
                    WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                    PCWSTR::null(),
                    Some(&mut status as *mut u32 as *mut c_void),
                    &mut len,
                    std::ptr::null_mut(),
                )
                .map_err(|e| format!("statut : {}", e.message()))?;

                let arrive = || {
                    let mut avail: u32 = 0;
                    WinHttpQueryDataAvailable(req, &mut avail).map_err(|e| format!("lecture : {}", e.message()))?;
                    Ok(avail as usize)
                };
                let lire = |place: &mut [u8]| {
                    let mut read: u32 = 0;
                    WinHttpReadData(req, place.as_mut_ptr() as *mut c_void, place.len() as u32, &mut read)
                        .map_err(|e| format!("lecture : {}", e.message()))?;
                    if let Some(n) = self.recus {
                        n.fetch_add(read.into(), Ordering::Relaxed);
                    }
                    Ok(read as usize)
                };
                Ok(Response { status, body: corps(self.max, arrive, lire)? })
            })();
            let _ = WinHttpCloseHandle(req);
            result
        }
    }
}

impl Drop for Http {
    fn drop(&mut self) {
        self.close_connect();
        unsafe {
            let _ = WinHttpCloseHandle(self.session);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::corps;

    #[test]
    fn une_reponse_sans_fin_est_arretee() {
        // Un serveur qui envoie sans jamais finir.
        let mut lus = 0;
        assert!(corps(10_000, || Ok(4096), |p| { lus += p.len(); Ok(p.len()) }).is_err());
        assert_eq!(lus, 8192);
        // Un morceau énorme est refusé avant de réserver sa place.
        assert!(corps(10_000, || Ok(usize::MAX), |_| panic!("lu")).is_err());
        let mut restent = [3, 7, 0].into_iter();
        assert_eq!(corps(10, || Ok(restent.next().unwrap()), |p| { p.fill(1); Ok(p.len()) }), Ok(vec![1; 10]));
    }
}
