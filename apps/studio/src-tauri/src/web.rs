use reqwest::{Client, Response, header};
use url::Url;

const UNAVAILABLE: &str =
    "L’API risponde, ma la pagina web di Grimoria non è disponibile a questo indirizzo.";
const REDIRECT: &str = "La pagina web reindirizza la richiesta. Usa l’indirizzo finale dell’istanza che espone direttamente il client Grimoria.";

fn module_address(server: &Url, html: &str) -> Result<Url, &'static str> {
    let document = dom_query::Document::from(html);
    if document
        .select_single("meta[name=application-name][content=Grimoria]")
        .is_empty()
    {
        return Err(UNAVAILABLE);
    }

    let base = match document.select_single("base[href]").attr("href") {
        Some(href) => server.join(href.as_ref()).map_err(|_| UNAVAILABLE)?,
        None => server.clone(),
    };
    let source = document
        .select_single("script[type=module][src]")
        .attr("src")
        .filter(|value| !value.trim().is_empty())
        .ok_or(UNAVAILABLE)?;
    let module = base.join(source.as_ref()).map_err(|_| UNAVAILABLE)?;
    if module.origin() != server.origin() {
        return Err(UNAVAILABLE);
    }
    Ok(module)
}

fn media_type(response: &Response) -> String {
    response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

pub async fn verify_page(client: &Client, server: &Url) -> Result<(), &'static str> {
    let page = client
        .get(server.clone())
        .header(header::ACCEPT, "text/html")
        .header(header::CACHE_CONTROL, "no-store")
        .send()
        .await
        .map_err(|_| UNAVAILABLE)?;
    if page.status().is_redirection() {
        return Err(REDIRECT);
    }
    if !page.status().is_success() || media_type(&page) != "text/html" {
        return Err(UNAVAILABLE);
    }
    let body = crate::read_bytes(page, 256 * 1024)
        .await
        .ok_or(UNAVAILABLE)?;
    let html = std::str::from_utf8(&body).map_err(|_| UNAVAILABLE)?;
    let module = module_address(server, html)?;
    let response = client.get(module).send().await.map_err(|_| UNAVAILABLE)?;
    if response.status().is_redirection() {
        return Err(REDIRECT);
    }
    if !response.status().is_success()
        || !matches!(
            media_type(&response).as_str(),
            "text/javascript"
                | "application/javascript"
                | "text/ecmascript"
                | "application/ecmascript"
        )
    {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{UNAVAILABLE, module_address};
    use url::Url;

    #[test]
    fn accepts_the_vite_module_relative_to_the_grimoria_origin() {
        let server = Url::parse("https://grimoria.example/").unwrap();
        for source in [
            "/assets/index-A91.js",
            "./assets/index-A91.js",
            "https://grimoria.example/assets/index-A91.js",
        ] {
            let html = format!(
                r#"<meta name="application-name" content="Grimoria"><script type="module" src="{source}"></script>"#
            );
            let module = module_address(&server, &html).unwrap();
            assert_eq!(
                module.as_str(),
                "https://grimoria.example/assets/index-A91.js"
            );
        }
    }

    #[test]
    fn rejects_default_pages_and_modules_on_a_different_origin() {
        let server = Url::parse("https://grimoria.example/").unwrap();
        for html in [
            r#"<title>It works!</title>"#,
            r#"<meta name="application-name" content="Grimoria"><script type="module" src="https://elsewhere.example/index.js"></script>"#,
            r#"<meta name="application-name" content="Grimoria"><script type="module" src=""></script>"#,
        ] {
            assert_eq!(module_address(&server, html).unwrap_err(), UNAVAILABLE);
        }
    }
}
