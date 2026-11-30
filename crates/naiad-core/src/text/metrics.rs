// Generated from @mermaid-js/core 13.0.0-alpha.4, `src/text/metrics.ts`, which upstream
// generates from font files with `tools/gen-metrics`. Do not edit by hand.
//
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License.
// See THIRD_PARTY_NOTICES at the repository root.

//! Embedded advance-width tables used by the deterministic [`TableMeasurer`](super::TableMeasurer).

/// One font face's vertical metrics and packed advance widths.
///
/// Vertical metrics are thousandths of an em (from `hhea`). `regular` and `bold` hold the
/// advance widths for U+0020..=U+007E followed by U+00A0..=U+00FF, two base-36 digits each.
pub(crate) struct Face {
    pub name: &'static str,
    pub ascent: u16,
    pub descent: u16,
    pub line_gap: u16,
    pub regular: &'static str,
    pub bold: &'static str,
}

pub(crate) static FACES: &[Face] = &[
    Face {
        name: "trebuchet ms",
        ascent: 939,
        descent: 222,
        line_gap: 0,
        regular: "8da791ekekgojm4ga7a7a7eka7a7a7ekekekekekekekekekekeka7a7ekekeka7lfgefqgmh1ewelisi67qd9g0e2jphqiqfiisg6ddg5i0gbnofhfufaa79va7ekekekelfhdrfhf5aadyf67xa7e087n2f6exfhfhatb9b0f6dmkodxdpd7a7eka7ek8da7ekekekfuekcmekjta7ekek00jtekekekcjcmekf6eka7ekcja7ekmmmmmma7gegegegegegeo3gmewewewew7q7q7q7qh1hqiqiqiqiqiqeki9i0i0i0i0fufgf6elelelelelelo9drf5f5f5f57x7x7x7xf9f6exexexexexekf5f6f6f6f6dpfddp",
        bold: "8da7a7gagaj0jm6da7a7c0gaa7a7a7augagagagagagagagagagaa7a7gagagac6lfhlgjh0hvftg7inj07qeth5fdkpijjjgbjpgze7h0iuhaokgph1fkb69vb6gagagaetg6e8g5fzaadygh8aa7f887nvgefqg7g8bvbzb0gfenlsfceueoc2gac2ga8da7gaekgafugacmgajtbxgaga00jtgagagacjcmgaf7eka7gacjbxgammmmmmc6hlhlhlhlhlhlpzh0ftftftft7q7q7q7qhvijjjjjjjjjjjgaj0iuiuiuiuh1fif6etetetetetetnze8fzfzfzfz8a8a8a8afqgefqfqfqfqfqgafqgfgfgfgfeug7eu",
    },
    Face {
        name: "verdana",
        ascent: 1005,
        descent: 210,
        line_gap: 0,
        regular: "9saycrmqhotwk77hcmcmhomqa4cma4cmhohohohohohohohohohocmcmmqmqmqf5rsj0j2jelfhkfzljkvbpcnj9fhnfkslvgrlvjbj0h4kcj0rhj1h3j1cmcmcmmqhohogphbehhbgk9shbhl7m9kgg7mr1hlgvhbhbbvehayhlggmqggggelhncmhnmq9sayhohohohocmhohorsf5hxmq00rshof2mqf2f2hohuhoa4hof2f5hxrsrsrsf5j0j0j0j0j0j0rcjehkhkhkhkbpbpbpbpljkslvlvlvlvlvmqlvkckckckch3gth8gpgpgpgpgpgpqjehgkgkgkgk7m7m7m7mh0hlgvgvgvgvgvmqgvhlhlhlhlgghbgg",
        bold: "9ib6gbo3jrzcny98f3f3jro3a1dca1j5jrjrjrjrjrjrjrjrjrjrb6b6o3o3o3h5qslkl6k4n2izi2mjn9f6fflfhpqcnjnmkdnmlqjqiymkl8vcl8khj8f3j5f3o3jrjrikjfgcjfigbqjfjs9ib7in9itejsj3jfjfdtghcojsi2r7ili3gljrf3jro39ib6jrjrjrjrf3jrjrqsgmnmo300qsjrgbo3gmgmjrk1jra1jrgmgmnmwuwuwuh5lklklklklklkuek4izizizizf6f6f6f6n2njnmnmnmnmnmo3nmmkmkmkmkkhkfjtikikikikikiksagcigigigig9i9i9i9iivjsj3j3j3j3j3o3j3jsjsjsjsi3jfi3",
    },
    Face {
        name: "arial",
        ascent: 905,
        descent: 212,
        line_gap: 33,
        regular: "7q7q9vfgfgopij5b9999atg87q997q7qfgfgfgfgfgfgfgfgfgfg7q7qg8g8g8fgs7ijijk2k2ijgzlmk27qdwijfgn5k2lmijlmk2ijgzk2ijq8ijijgz7q7q7qd1fg99fgfgdwfgfg7qfgfg6666dw66n5fgfgfgfg99dw7qfgdwk2dwdwdw9a789ag87q99fgfgfgfg78fg99khaafgg800khfcb4f9999999g0ex999999a5fgn6n6n6gzijijijijijijrsk2ijijijij7q7q7q7qk2k2lmlmlmlmlmg8lmk2k2k2k2ijijgzfgfgfgfgfgfgopdwfgfgfgfg7q7q7q7qfgfgfgfgfgfgfgf9gzfgfgfgfgdwfgdw",
        bold: "7q99d6fgfgopk26m9999atg87q997q7qfgfgfgfgfgfgfgfgfgfg9999g8g8g8gzr3k2k2k2k2ijgzlmk27qfgk2gzn5k2lmijlmk2ijgzk2ijq8ijijgz997q99g8fg99fggzfggzfg99gzgz7q7qfg7qopgzgzgzgzatfg99gzfglmfgfgdwat7satg87q99fgfgfgfg7sfg99khaafgg800khfcb4f9999999g0fg999999a5fgn6n6n6gzk2k2k2k2k2k2rsk2ijijijij7q7q7q7qk2k2lmlmlmlmlmg8lmk2k2k2k2ijijgzfgfgfgfgfgfgopfgfgfgfgfg7q7q7q7qgzgzgzgzgzgzgzf9gzgzgzgzgzfggzfg",
    },
    Face {
        name: "courier new",
        ascent: 833,
        descent: 300,
        line_gap: 0,
        regular: "gogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogo00gogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogo",
        bold: "gogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogo00gogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogo",
    },
];
