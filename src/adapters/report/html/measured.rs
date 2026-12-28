//! The measured-values section: every function and every file with what it
//! measures against its limit, also below the limit.

use super::html_escape;
use super::views::HtmlComplexityFunctionRow;
use crate::adapters::report::measured_rows::against;
use crate::domain::analysis_data::FileRecord;

/// Operation: table formatting, no own calls besides the escaping helpers.
pub(super) fn format_measured_section(
    functions: &[HtmlComplexityFunctionRow],
    files: &[FileRecord],
) -> String {
    let mut html = format!(
        "<details>\n<summary>Measured values \u{2014} {} functions, {} files</summary>\n\
         <div class=\"detail-content\">\n\
         <table>\n<thead><tr><th>Function</th><th>File</th><th>Line</th><th>Lines</th>\
         <th>Cognitive</th><th>Cyclomatic</th><th>Nesting</th><th>Parameters</th></tr></thead>\n<tbody>\n",
        functions.len(),
        files.len(),
    );
    functions.iter().for_each(|f| {
        let l = &f.limits;
        html.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
            html_escape(&f.qualified_name),
            html_escape(&f.file),
            f.line,
            against(f.function_lines, l.function_lines),
            against(f.cognitive, l.cognitive),
            against(f.cyclomatic, l.cyclomatic),
            against(f.max_nesting, l.nesting),
            against(f.parameter_count, l.parameters),
        ));
    });
    html.push_str(
        "</tbody></table>\n<table>\n<thead><tr><th>File</th><th>Production lines</th><th>Nearly full</th></tr></thead>\n<tbody>\n",
    );
    files.iter().for_each(|f| {
        html.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td></tr>\n",
            html_escape(&f.file),
            against(f.production_lines, Some(f.length_limit)),
            if f.nearly_full { "yes" } else { "" },
        ));
    });
    html.push_str("</tbody></table>\n</div>\n</details>\n\n");
    html
}
