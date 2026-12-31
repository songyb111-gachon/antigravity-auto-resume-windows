//! What the published plugins were made of: one row a release, checked against `rust/fixtures/published/plugins.json`.
use super::payload::{ADVANCED_PLUGIN_SKILL, Edition, PLUGIN_SKILL};

/// The SHA-256 of files that every release carried alike.
const ON_STOP: &str = "de040a6ad4c29db0fcd969e10fcd3df8294fc2f081474aa1821f875f16886dd9";
const RUN_MCP: &str = "f0cf887bcf27ff1a8b95d91b760052cd62bb9e0fb1554a90e6c4299dbb8ca253";
const ADVANCED_SKILL: &str = "421a722ee00b9116416782c9ce040f3c6d4e021005728f10396bc6fa1d524d59";

pub(crate) struct Release {
    /// The tools' server and the skill came with 0.1.0. Both pre-releases had neither.
    pub(crate) server: Option<&'static str>,
    skill: Option<&'static str>,
    relay: &'static str,
    standard: &'static str,
    advanced: Option<&'static str>,
}

/// Only unmarked Python releases need rows. For native builds plug-inst
/// records the hashes of the actual binaries and rendered documents in
/// .resume-files.json and binds the whole index to the target and owner.
pub(crate) const RELEASES: [Release; 7] = [
    // 0.1.0-alpha
    Release {
        server: None,
        skill: None,
        relay: "4d4b9553e987eda11d2f09be26bf08db6b5b416c5b40947bd6a658b84b836a45",
        standard: "f8327ad1def303f294ec98dcb3eb4e9e0678a08493b3d5fe6a7a30cc7b72219d",
        advanced: None,
    },
    // 0.1.0-beta
    Release {
        server: None,
        skill: None,
        relay: "f5ffd73fcf5ed957eaa779fcda3c29637f48a27ced094e53180034b94c12b030",
        standard: "0ce5a5d9df3587b8a25415e23e27aee616edf29970ab02fb6725e99598a9ad31",
        advanced: None,
    },
    // 0.1.0
    Release {
        server: Some("auto-resume"),
        skill: Some("8b0da2f81fe40d5a9e3746eb0e583911bdad69a629fcb305d2349a9af9a9649a"),
        relay: "3a4663b7baf0c337fa12f10d19ba701c96fe473d56c43083f810d96822c191a4",
        standard: "3bf2fce14f00635bbf251d11c1749b8da3bfad8f233cace2b517c09ecb6b860e",
        advanced: None,
    },
    // 0.1.1
    Release {
        server: Some("auto-resume"),
        skill: Some("8b0da2f81fe40d5a9e3746eb0e583911bdad69a629fcb305d2349a9af9a9649a"),
        relay: "3a4663b7baf0c337fa12f10d19ba701c96fe473d56c43083f810d96822c191a4",
        standard: "6d858f71a62506d240ed8271b487130ed88c63107168e0718bff569a7b4ec852",
        advanced: None,
    },
    // 0.1.2
    Release {
        server: Some("resume"),
        skill: Some("a07c1a581add891e3cc1dbb0814b0850063c224e088fba3fb7f8bfe444e1a806"),
        relay: "8ccb785be0c37e76910bb1d3304e196823e2e7d9adba5e7c82aa14e70c00b360",
        standard: "0fd2f3ae574d724ce0c8175ea3285aba2b005700eb4b2d4889012f767c032cc0",
        advanced: Some("dfb420b7a51962a8c020a5c8c89444baa21e6fcdbddd4dbfb121b23ff8d19048"),
    },
    // 0.1.3
    Release {
        server: Some("resume"),
        skill: Some("a07c1a581add891e3cc1dbb0814b0850063c224e088fba3fb7f8bfe444e1a806"),
        relay: "8ccb785be0c37e76910bb1d3304e196823e2e7d9adba5e7c82aa14e70c00b360",
        standard: "1adb65e34d7f9480a0d9f3308f4b84fe23a72ebe0b9c57fdf9834e723ca0e669",
        advanced: Some("a80e566205f1894fa4c13ce2e3d0d3dbc6b7af2bbd939a099d0b0788e12f579c"),
    },
    // 0.1.4
    Release {
        server: Some("resume"),
        skill: Some("a07c1a581add891e3cc1dbb0814b0850063c224e088fba3fb7f8bfe444e1a806"),
        relay: "8ccb785be0c37e76910bb1d3304e196823e2e7d9adba5e7c82aa14e70c00b360",
        standard: "be5ccb1f4f6eef7318447f0f722a84eab722acb41f69cacc85c8030a37cf41c1",
        advanced: Some("aeb193f3c547df7e57de589c17bae42bbe7b47cf484dfd31753b906d038f5196"),
    },
];

impl Release {
    /// The editions it was published in, each with its manifest's hash.
    pub(crate) fn manifests(&self) -> impl Iterator<Item = (Edition, &'static str)> {
        let standard = Some((Edition::Standard, self.standard));
        let advanced = self.advanced.map(|digest| (Edition::Advanced, digest));
        standard.into_iter().chain(advanced)
    }

    /// The files that are the same in every installation.
    pub(crate) fn fixed(
        &self,
        edition: Edition,
    ) -> impl Iterator<Item = (&'static str, &'static str)> {
        let tools = self.server.map(|_| ("mcp/run_mcp.py", RUN_MCP));
        let skill = self.skill.map(|digest| (PLUGIN_SKILL, digest));
        let advanced =
            (edition == Edition::Advanced).then_some((ADVANCED_PLUGIN_SKILL, ADVANCED_SKILL));
        [
            ("scripts/on_stop.py", ON_STOP),
            ("sidecars/relay/run_relay.py", self.relay),
        ]
        .into_iter()
        .chain(tools)
        .chain(skill)
        .chain(advanced)
    }
}
