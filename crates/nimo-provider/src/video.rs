//! Reviewed OpenRouter video contracts. Discovery still owns models, settings, and prices.
use crate::{ModelCaps, ModelKind};
use nimo_core::{
    Error, Result,
    money::{Usd, price_times},
};
use serde_json::{Value, json};

pub const INLINE_CONTRACT: &str = "openrouter-video-data-url/0.1";
pub const MAX_INLINE_IMAGE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_VIDEO_REQUEST_BYTES: usize = 16 * 1024 * 1024;
const INLINE_SOURCE: &str = "https://github.com/OpenRouterTeam/skills/blob/main/skills/openrouter-video/SKILL.md#parameters";
const WAN_SOURCE: &str =
    "https://www.alibabacloud.com/help/en/model-studio/wan3-video-generation-api-reference/";

fn reviewed_wan(model: &ModelCaps) -> bool {
    model.id == "alibaba/wan-3.0" && model.raw["canonical_slug"] == "alibaba/wan-3.0-20260824"
}

/// Normalize only records obtained from the OpenRouter video catalog. Unknown reference
/// capacity is never inferred from first-frame support, prose, or the existence of a price.
pub(crate) fn openrouter_model(mut raw: Value) -> Result<ModelCaps> {
    if !raw.is_object() {
        return Err(Error::new(
            5,
            "PROVIDER_SCHEMA",
            "Video catalog record must be an object",
        ));
    }
    raw["nimo_video_delivery"] = json!({
        "contract": INLINE_CONTRACT,
        "source": INLINE_SOURCE,
        "checked_at": "2026-11-24"
    });
    // Prevent stale/provider-supplied annotations from certifying an unrelated revision.
    raw.as_object_mut()
        .expect("catalog model object")
        .remove("nimo_video_reference_contract");
    let mut model = ModelCaps::from_raw(raw, ModelKind::Video)?;
    if reviewed_wan(&model) {
        let capacity_absent = model.raw["max_input_references"].is_null()
            && model
                .raw
                .pointer("/supported_parameters/input_references")
                .is_none_or(Value::is_null);
        if model.reference_limit.is_some() || capacity_absent {
            model.reference_limit = Some(model.reference_limit.unwrap_or(10).min(10));
        }
        model.raw["nimo_video_reference_contract"] = json!({
            "source": WAN_SOURCE,
            "checked_at": "2026-11-24",
            "canonical_slug": "alibaba/wan-3.0-20260824",
            "max_images": 10,
            "min_duration": 2,
            "max_duration": 30,
            "resolutions": ["480p", "720p", "1080p"],
            "aspect_ratios": ["16:9", "4:3", "1:1", "3:4", "9:16"],
            "min_dimension": 240,
            "max_dimension": 8000,
            "max_aspect_ratio": 8,
            "max_image_bytes": 20_000_000,
            "mime_types": ["image/png", "image/jpeg", "image/webp"],
            "opaque_images_only": true
        });
    }
    model.raw["nimo_video_pricing_contract"] = json!({
        "method": "maximum explicit output-second SKU plus all per-input-image fees; no discounts",
        "source": "https://openrouter.ai/blog/insights/image-to-video-models-compared/",
        "checked_at": "2026-11-24"
    });
    Ok(model)
}

fn resolution_suffix(suffix: &str) -> bool {
    matches!(
        suffix,
        "360p" | "480p" | "720p" | "768p" | "1080p" | "1k" | "2k" | "4k"
    )
}

fn output_seconds_sku(key: &str) -> Option<(&'static str, bool)> {
    if let Some(suffix) = key.strip_prefix("per-video-second") {
        return (suffix.is_empty() || suffix.strip_prefix('-').is_some_and(resolution_suffix))
            .then_some(("per-video-second", false));
    }
    for (prefix, cents) in [
        ("duration_seconds_without_audio", false),
        ("duration_seconds_with_audio", false),
        ("duration_seconds", false),
        ("cents_per_video_output_second", true),
        ("cents_per_second_output", true),
    ] {
        if let Some(suffix) = key.strip_prefix(prefix)
            && (suffix.is_empty() || suffix.strip_prefix('_').is_some_and(resolution_suffix))
        {
            return Some((
                if prefix.starts_with("duration_seconds") {
                    "duration_seconds"
                } else {
                    prefix
                },
                cents,
            ));
        }
    }
    None
}

fn component(price: &Value, count: u64, cents: bool) -> Result<Usd> {
    let price = price
        .as_str()
        .ok_or_else(|| Error::new(6, "UNKNOWN_PRICING", "Expected a decimal video SKU price"))?;
    let amount = price_times(price, count)?;
    // Convert cents to USD after decimal arithmetic, rounding UP to a USD micro.
    if cents {
        Ok(Usd(amount.0 / 100 + u64::from(amount.0 % 100 != 0)))
    } else {
        Ok(amount)
    }
}

impl ModelCaps {
    /// The reviewed Wan revision accepts one MP3 alongside still references.
    /// It bills output seconds and input *video* seconds. Audio has no extra
    /// SKU. Any change in billing units must be reviewed before a purchase.
    pub fn supports_performance_reference(&self) -> bool {
        reviewed_wan(self)
            && self.generate_audio
            && self.raw["nimo_video_endpoint_bound"]["endpoint_tag"] == "alibaba"
            && self.raw["input_modalities"]
                .as_array()
                .is_some_and(|parts| parts.iter().any(|part| part["type"] == "audio"))
            && self.raw["pricing_skus"].as_object().is_some_and(|skus| {
                skus.contains_key("duration_seconds_1080p")
                    && skus.keys().all(|key| {
                        ["480p", "720p", "1080p"].iter().any(|r| {
                            key == &format!("duration_seconds_{r}")
                                || key == &format!("input_video_seconds_{r}")
                        })
                    })
            })
    }

    /// Quote text and still images only. Image fees include frames as well as references.
    /// Bound all supported output variants without assuming discounts or free allowances.
    pub fn quote_video_with_inputs(
        &self,
        seconds: u32,
        resolution: &str,
        aspect: &str,
        image_count: usize,
    ) -> Result<Usd> {
        if self.kind != ModelKind::Video
            || !self.durations.contains(&seconds)
            || !self.resolutions.iter().any(|s| s == resolution)
            || !self.aspect_ratios.iter().any(|s| s == aspect)
        {
            return Err(Error::new(
                4,
                "MODEL_INCOMPATIBLE",
                "Video duration, resolution, or aspect ratio is unsupported",
            ));
        }
        let contract = &self.raw["nimo_video_reference_contract"];
        if !contract.is_null()
            && (u64::from(seconds) < contract["min_duration"].as_u64().unwrap_or(u64::MAX)
                || u64::from(seconds) > contract["max_duration"].as_u64().unwrap_or(0)
                || !contract["resolutions"]
                    .as_array()
                    .is_some_and(|values| values.iter().any(|v| v == resolution))
                || !contract["aspect_ratios"]
                    .as_array()
                    .is_some_and(|values| values.iter().any(|v| v == aspect)))
        {
            return Err(Error::new(
                4,
                "MODEL_INCOMPATIBLE",
                "Video settings exceed the reviewed provider contract",
            ));
        }
        let skus = self.raw["pricing_skus"]
            .as_object()
            .ok_or_else(|| Error::new(6, "UNKNOWN_PRICING", "Model has no video pricing SKUs"))?;
        let mut maximum = None;
        let mut output_family = None;
        let mut inputs = Usd(0);
        for (key, price) in skus {
            if let Some((family, cents)) = output_seconds_sku(key) {
                if output_family.is_some_and(|previous| previous != family) {
                    return Err(Error::new(
                        6,
                        "UNKNOWN_PRICING",
                        "Mixed output billing families have no verified additive or alternative semantics",
                    ));
                }
                output_family = Some(family);
                let cost = component(price, u64::from(seconds), cents)?;
                maximum = Some(maximum.map_or(cost, |previous: Usd| previous.max(cost)));
            } else if matches!(
                key.as_str(),
                "cents_per_image_input" | "reference_images" | "reference_input_images"
            ) {
                inputs = inputs.plus(component(
                    price,
                    image_count as u64,
                    key == "cents_per_image_input",
                )?)?;
            } else if reviewed_wan(self)
                && let Some(resolution) = key.strip_prefix("input_video_seconds_")
                && matches!(resolution, "480p" | "720p" | "1080p")
                && skus.contains_key(&format!("duration_seconds_{resolution}"))
            {
                // Wan bills actual input clip seconds separately. Validate even unused
                // rates. submit_video rejects clips, so the input duration here is zero.
                component(price, 1, false)?;
            } else {
                return Err(Error::new(
                    6,
                    "UNKNOWN_PRICING",
                    "Video pricing includes an unverified billing unit; no request will be purchased",
                ));
            }
        }
        maximum
            .ok_or_else(|| Error::new(6, "UNKNOWN_PRICING", "No bounded video output price"))?
            .plus(inputs)
    }

    pub fn supports_inline_video_images(&self) -> bool {
        self.kind == ModelKind::Video
            && self.raw["nimo_video_delivery"]["contract"] == INLINE_CONTRACT
    }

    pub fn validate_video_image(
        &self,
        width: u32,
        height: u32,
        mime: &str,
        opaque: bool,
    ) -> Result<()> {
        let contract = &self.raw["nimo_video_reference_contract"];
        if contract.is_null() {
            return Ok(());
        }
        let min = contract["min_dimension"].as_u64().unwrap_or(u64::MAX);
        let max = contract["max_dimension"].as_u64().unwrap_or(0);
        let ratio = contract["max_aspect_ratio"].as_u64().unwrap_or(0);
        let width = u64::from(width);
        let height = u64::from(height);
        if width < min
            || height < min
            || width > max
            || height > max
            || width.max(height) > width.min(height).saturating_mul(ratio)
            || !contract["mime_types"]
                .as_array()
                .is_some_and(|types| types.iter().any(|t| t == mime))
            || (contract["opaque_images_only"] == true && !opaque)
        {
            return Err(Error::new(
                4,
                "VIDEO_IMAGE_UNSUPPORTED",
                "Approved input does not meet the model's documented image dimensions, MIME, aspect ratio, or opacity limits",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn performance_quote_is_bound_to_the_reviewed_endpoint_and_units() {
        let mut model = openrouter_model(json!({
            "id":"alibaba/wan-3.0","canonical_slug":"alibaba/wan-3.0-20260824",
            "generate_audio":true,"supported_resolutions":["1080p"],
            "supported_aspect_ratios":["16:9"],"supported_durations":[9],
            "input_modalities":[{"type":"image"},{"type":"audio"}],
            "pricing_skus":{"duration_seconds_1080p":"0.2","input_video_seconds_1080p":"0.2"}
        }))
        .unwrap();
        assert!(!model.supports_performance_reference());
        model.raw["nimo_video_endpoint_bound"] = json!({"endpoint_tag":"alibaba"});
        assert!(model.supports_performance_reference());
        assert_eq!(
            model
                .quote_video_with_inputs(9, "1080p", "16:9", 3)
                .unwrap(),
            Usd(1_800_000)
        );
        let mut no_audio = model.clone();
        no_audio.raw["input_modalities"] = json!([{"type":"image"}]);
        assert!(!no_audio.supports_performance_reference());
        model.raw["pricing_skus"]["input_audio_seconds"] = json!("0.1");
        assert!(!model.supports_performance_reference());
        assert!(
            model
                .quote_video_with_inputs(9, "1080p", "16:9", 3)
                .is_err()
        );
    }

    fn raw(prices: Value) -> Value {
        json!({"id":"fixture/video", "supported_durations":[6], "supported_resolutions":["1080p"], "supported_aspect_ratios":["16:9"], "pricing_skus": prices})
    }

    #[test]
    fn current_second_skus_bound_all_resolution_and_audio_variants() {
        let model = openrouter_model(raw(json!({
            "duration_seconds_without_audio":"0.05",
            "duration_seconds_without_audio_720p":"0.03",
            "duration_seconds_with_audio":"0.08",
            "duration_seconds_with_audio_720p":"0.05"
        })))
        .unwrap();
        assert_eq!(model.quote_video(6, "1080p", "16:9").unwrap(), Usd(480_000));
        assert_eq!(
            model.quote_video(5, "1080p", "16:9").unwrap_err().code,
            "MODEL_INCOMPATIBLE"
        );
    }

    #[test]
    fn cents_and_every_input_image_fee_are_included_with_upward_rounding() {
        let model = openrouter_model(raw(
            json!({"cents_per_video_output_second_1080p":"14", "cents_per_image_input":"1"}),
        ))
        .unwrap();
        assert_eq!(
            model
                .quote_video_with_inputs(6, "1080p", "16:9", 2)
                .unwrap(),
            Usd(860_000)
        );
        let rounded = openrouter_model(raw(json!({"cents_per_second_output":"0.000001"}))).unwrap();
        assert_eq!(rounded.quote_video(6, "1080p", "16:9").unwrap(), Usd(1));
        let dollars = openrouter_model(raw(json!({"duration_seconds":"0.1", "reference_images":"0.04", "reference_input_images":"0.02"}))).unwrap();
        assert_eq!(
            dollars
                .quote_video_with_inputs(6, "1080p", "16:9", 2)
                .unwrap(),
            Usd(720_000)
        );
    }

    #[test]
    fn wan_input_clip_rates_apply_to_zero_seconds_for_still_images() {
        let mut value = raw(json!({
            "duration_seconds_1080p": "0.2",
            "input_video_seconds_1080p": "0.5",
            "reference_images": "0.01"
        }));
        let quote = |data| {
            openrouter_model(data)
                .unwrap()
                .quote_video_with_inputs(6, "1080p", "16:9", 3)
        };
        assert!(quote(value.clone()).is_err());
        value["id"] = json!("alibaba/wan-3.0");
        value["canonical_slug"] = json!("alibaba/wan-3.0-future");
        assert!(quote(value.clone()).is_err());
        value["canonical_slug"] = json!("alibaba/wan-3.0-20260824");
        assert_eq!(quote(value.clone()).unwrap(), Usd(1_230_000));
        for prices in [
            json!({"input_video_seconds_1080p":"0.2"}),
            json!({"duration_seconds_1080p":"0.2","input_video_seconds_720p":"0.1"}),
            json!({"duration_seconds_1080p":"0.2","input_video_seconds_1080p":"-0.1"}),
            json!({"duration_seconds_1080p":"0.2","input_video_seconds_1080p":0.1}),
            json!({"duration_seconds_1080p":"0.2","input_video_seconds_1080p_extra":"0.1"}),
            json!({"duration_seconds_4k":"0.2","input_video_seconds_4k":"0.1"}),
        ] {
            value["pricing_skus"] = prices;
            assert_eq!(quote(value.clone()).unwrap_err().code, "UNKNOWN_PRICING");
        }
    }

    #[test]
    fn unknown_or_malformed_video_billing_never_becomes_a_quote() {
        for prices in [
            json!({}),
            json!({"generate":"0.5"}),
            json!({"video_tokens":"0.000007"}),
            json!({"duration_seconds":"0.1","unknown_input_unit":"0.01"}),
            json!({"duration_seconds":"0.1","cents_per_second_output":"1"}),
            json!({"duration_seconds":"0.1","duration_seconds_input_video":"0.2"}),
            json!({"duration_seconds1080p":"0.1"}),
            json!({"duration_seconds_":"0.1"}),
            json!({"duration_seconds":"-1"}),
            json!({"duration_seconds":0.1}),
            json!({"duration_seconds":"18446744073709551615"}),
        ] {
            let model = openrouter_model(raw(prices)).unwrap();
            assert!(
                model
                    .quote_video_with_inputs(6, "1080p", "16:9", 2)
                    .is_err()
            );
        }
    }

    #[test]
    fn reference_capacity_needs_explicit_metadata_or_an_exact_reviewed_revision() {
        let mut value = raw(json!({"duration_seconds":"0.2"}));
        value["supported_frame_images"] = json!(["first_frame", "last_frame"]);
        let unknown = openrouter_model(value.clone()).unwrap();
        assert!(unknown.supports_inline_video_images());
        assert_eq!(unknown.reference_limit, None);
        value["supported_parameters"] = json!({"input_references":{"type":"range","max":4}});
        assert_eq!(
            openrouter_model(value.clone()).unwrap().reference_limit,
            Some(4)
        );
        value
            .as_object_mut()
            .unwrap()
            .remove("supported_parameters");
        value["id"] = json!("alibaba/wan-3.0");
        value["canonical_slug"] = json!("alibaba/wan-3.0-20260824");
        let reviewed = openrouter_model(value.clone()).unwrap();
        assert_eq!(reviewed.reference_limit, Some(10));
        assert!(reviewed.raw["nimo_video_reference_contract"]["source"].is_string());
        reviewed
            .validate_video_image(256, 256, "image/png", true)
            .unwrap();
        for (width, height, mime, opaque) in [
            (239, 256, "image/png", true),
            (8001, 256, "image/png", true),
            (3000, 256, "image/png", true),
            (256, 256, "image/gif", true),
            (256, 256, "image/png", false),
        ] {
            assert_eq!(
                reviewed
                    .validate_video_image(width, height, mime, opaque)
                    .unwrap_err()
                    .code,
                "VIDEO_IMAGE_UNSUPPORTED"
            );
        }
        value["max_input_references"] = json!(2);
        assert_eq!(
            openrouter_model(value.clone()).unwrap().reference_limit,
            Some(2)
        );
        value["max_input_references"] = json!("unknown");
        assert_eq!(
            openrouter_model(value.clone()).unwrap().reference_limit,
            None
        );
        value
            .as_object_mut()
            .unwrap()
            .remove("max_input_references");
        value["canonical_slug"] = json!("alibaba/wan-3.0-future-revision");
        // A cached annotation cannot carry the old profile onto a different model revision.
        value["nimo_video_reference_contract"] =
            reviewed.raw["nimo_video_reference_contract"].clone();
        let changed = openrouter_model(value).unwrap();
        assert_eq!(changed.reference_limit, None);
        assert!(changed.raw["nimo_video_reference_contract"].is_null());
        assert!(openrouter_model(Value::Null).is_err());
    }
}
