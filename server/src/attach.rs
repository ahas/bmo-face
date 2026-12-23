//! What this unit states of itself as it serves (bmo-app-sdk's `docs/attach.md`): where its screen is served.

use std::collections::BTreeMap;

use bmo_app_attach::Offer;
use serde_json::Value;

/// The console bundle's words by language.
const PACKS: [(&str, &str); 4] = [
  ("en", include_str!("../../client/i18n/locales/en.yaml")),
  ("ja", include_str!("../../client/i18n/locales/ja.yaml")),
  ("ko", include_str!("../../client/i18n/locales/ko.yaml")),
  ("zh-CN", include_str!("../../client/i18n/locales/zh-CN.yaml")),
];

/// The attachment: the screen's title.
pub fn offer() -> Result<Offer, String> {
  let name = PACKS
    .iter()
    .map(|(language, pack)| {
      let words: Value = serde_saphyr::from_str(pack)
        .map_err(|why| format!("the words in {language} do not read: {why}"))?;
      let title = words["face"]["title"]
        .as_str()
        .ok_or_else(|| format!("the words in {language} hold no title"))?;

      Ok(((*language).to_owned(), title.to_owned()))
    })
    .collect::<Result<BTreeMap<_, _>, String>>()?;

  Ok(Offer {
    name,
    icon: "i-material-symbols-face-outline".to_owned(),
    links: Vec::new(),
    fills: Vec::new(),
    section: None,
    removal: None,
    words: BTreeMap::new(),
  })
}
