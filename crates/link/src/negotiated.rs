use rtc::sdp::{description::session::SessionDescription, extmap::*};
use std::collections::BTreeSet;

// Never format text from the answer. Even extension URIs can contain private data.
pub fn names(answer: &SessionDescription) -> String {
    let mut tracks = Vec::new();
    for media in &answer.media_descriptions {
        let kind = match media.media_name.media.as_str() {
            "audio" => "audio",
            "video" => "video",
            _ => continue,
        };
        if media.media_name.port.value == 0
            || media.has_attribute("inactive")
            || media.has_attribute("sendonly")
        {
            continue;
        }
        let mut feedback = BTreeSet::new();
        let mut extensions = BTreeSet::new();
        for a in answer.attributes.iter().chain(&media.attributes) {
            let Some(value) = &a.value else { continue };
            let mut fields = value.split_ascii_whitespace();
            let Some(id) = fields.next() else { continue };
            match a.key.as_str() {
                "rtcp-fb" if id == "*" || media.media_name.formats.iter().any(|pt| pt == id) => {
                    feedback.insert(match (fields.next(), fields.next()) {
                        (Some("transport-cc"), None) => "transport-cc",
                        (Some("goog-remb"), None) => "goog-remb",
                        (Some("nack"), None) => "nack",
                        (Some("nack"), Some("pli")) => "nack pli",
                        (Some("ccm"), Some("fir")) => "ccm fir",
                        _ => continue,
                    });
                }
                "extmap" if !id.ends_with("/sendonly") && !id.ends_with("/inactive") => {
                    extensions.insert(match fields.next() {
                        Some(TRANSPORT_CC_URI) => "transport-wide-cc",
                        Some(SDES_MID_URI) => "mid",
                        Some(SDES_RTP_STREAM_ID_URI) => "rtp-stream-id",
                        Some(SDES_REPAIR_RTP_STREAM_ID_URI) => "repaired-rtp-stream-id",
                        Some(ABS_SEND_TIME_URI) => "abs-send-time",
                        Some(AUDIO_LEVEL_URI) => "audio-level",
                        _ => continue,
                    });
                }
                _ => {}
            }
        }
        let names = |set: BTreeSet<&str>| set.into_iter().collect::<Vec<_>>().join(",");
        tracks.push(format!(
            "{kind} feedback=[{}] extensions=[{}]",
            names(feedback),
            names(extensions)
        ));
    }
    tracks.join(" ")
}
