gpui: Set the space between letters with `Styled::letter_spacing`, which
children inherit like the other text styles. Negative values tighten the text.
`TextStyle` and `TextRun` have a new `letter_spacing` field. If you list every
field when building a `TextStyle`, set it to `px(0.)`. When building a `TextRun`,
copy it from the `TextStyle` or set it to `px(0.)`.
