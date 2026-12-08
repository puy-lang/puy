program MarkdownGfm;

// The GFM extensions (tables, strikethrough, task list items, extended autolinks) are on by
// default and off with Gfm = False; HardBreaks writes line endings in paragraphs as <br />.
// A zeroed TMarkdownOptions (not from Default) has Gfm = False.
uses System.SysUtils, Puy.Markdown;

const
  Source =
    '| left | center | right | none |' + sLineBreak +
    '|:-----|:------:|------:|------|' + sLineBreak +
    '| a | b | c |' + sLineBreak +
    '| 1 | 2 | 3 | 4 | 5 |' + sLineBreak +
    sLineBreak +
    '~~gone~~ ~one~ ~~~three~~~' + sLineBreak +
    sLineBreak +
    '- [ ] todo' + sLineBreak +
    '- [x] done' + sLineBreak +
    sLineBreak +
    'www.example.com https://example.com/a?b. user@example.com' + sLineBreak +
    sLineBreak +
    'line one' + sLineBreak +
    'line two' + sLineBreak;

begin
  WriteLn('--- default');
  Write(TMarkdown.ToHtml(Source));

  var O := TMarkdownOptions.Default;
  O.Gfm := False;
  WriteLn('--- gfm off');
  Write(TMarkdown.ToHtml(Source, O));

  O := TMarkdownOptions.Default;
  O.HardBreaks := True;
  WriteLn('--- hard breaks');
  Write(TMarkdown.ToHtml('line one' + sLineBreak + 'line two' + sLineBreak + 'line three', O));

  var Zero: TMarkdownOptions := Default(TMarkdownOptions);
  WriteLn('--- zeroed options');
  Write(TMarkdown.ToHtml('~~x~~ www.example.com', Zero));
end.
