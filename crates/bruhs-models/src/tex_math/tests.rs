use super::*;

fn opts(display: bool) -> MathOptions {
    MathOptions {
        font_size: if display { 15.0 } else { 13.0 },
        display,
    }
}

#[test]
fn renders_quadratic_formula_with_fraction_and_radical() {
    let svg = render_tex(r"x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}", &opts(true)).unwrap();
    assert!(svg.starts_with("<svg "));
    assert!(svg.ends_with("</svg>"));
    assert!(svg.contains("<line "));
    assert!(svg.contains("<path "));
    assert!(svg.contains("±"));
}

#[test]
fn renders_sum_and_integral_limits_in_display_and_inline() {
    let display_svg =
        render_tex(r"\sum_{i=1}^{n} i^2 = \frac{n(n+1)(2n+1)}{6}", &opts(true)).unwrap();
    assert!(display_svg.contains("∑"));
    let inline_svg = render_tex(r"\int_0^\infty e^{-x^2}\,dx", &opts(false)).unwrap();
    assert!(inline_svg.contains("∫"));
    assert!(inline_svg.contains("∞"));
}

#[test]
fn renders_matrices_cases_and_aligned_environments() {
    let mat = render_tex(r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}", &opts(true)).unwrap();
    assert!(mat.contains("<svg "));
    assert!(mat.contains("<path "));

    let cases = render_tex(
        r"|x| = \begin{cases} x & \text{if } x \ge 0 \\ -x & \text{otherwise} \end{cases}",
        &opts(true),
    )
    .unwrap();
    assert!(cases.contains("≥"));
    assert!(cases.contains("otherwise"));
}

#[test]
fn renders_unicode_variants_accents_and_xml_escapes() {
    let svg = render_tex(
        r"\forall x \in \mathbb{R}^n, \hat{x} < \vec{y} & \tilde{z}",
        &opts(true),
    )
    .unwrap();
    assert!(svg.contains("ℝ"));
    assert!(svg.contains("∀"));
    assert!(svg.contains("&lt;"));
}

#[test]
fn rejects_invalid_and_empty_tex() {
    assert!(render_tex("   ", &opts(false)).is_err());
    assert!(render_tex(r"\frac{a}{b", &opts(true)).is_err());
    assert!(render_tex(r"x + }", &opts(false)).is_err());
    assert!(render_tex(r"\left( x + 1", &opts(false)).is_err());
    assert!(render_tex(r"\begin{pmatrix} 1 \end{bmatrix}", &opts(true)).is_err());
}
