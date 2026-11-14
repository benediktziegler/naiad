//! Flowcharts on the `swimlane` layout (what `swimlane-beta` draws): the flowchart parser, core's
//! swimlane engine and the lane drawing.
#![no_main]

naiad_fuzz::libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let src = naiad_fuzz::source(data);
    let pre = naiad_core::preprocess::preprocess(&src);
    let theme = naiad_core::theme::ThemeConfig {
        engine: naiad_core::layout::GraphEngine::Swimlane(Default::default()),
        ..Default::default()
    };
    let result = naiad_flowchart::render_preprocessed(
        &src,
        &pre,
        &Default::default(),
        &theme,
        &naiad_core::text::TableMeasurer,
        naiad_fuzz::ID,
    );
    naiad_fuzz::check(&src, &result);
});
