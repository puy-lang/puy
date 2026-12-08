program MarkdownLimits;

// The limits of TMarkdown.ToHtml: block quotes and list items nest MaxNesting deep (64 when
// 0 or less) and the markers beyond are text; emphasis and links nest as deep; references
// expand to at most 10 times the input length or 64 KiB of URLs and titles, and the links past
// that stay text; short table rows are padded with empty cells up to the input length or 65,536
// cells in all, and the rows after that stay short.
// Malformed input never raises.
uses System.SysUtils, Puy.Markdown;

function Count(const Sub, S: string): Integer;
begin
  Result := (Length(S) - Length(StringReplace(S, Sub, '', [TReplaceFlag.rfReplaceAll]))) div Length(Sub);
end;

begin
  var O := TMarkdownOptions.Default;
  O.MaxNesting := 3;
  WriteLn('--- quotes, MaxNesting 3');
  Write(TMarkdown.ToHtml('> > > > > deep', O));
  WriteLn('--- lists, MaxNesting 3');
  Write(TMarkdown.ToHtml('- a' + sLineBreak + '  - b' + sLineBreak + '    - c' + sLineBreak + '      - d', O));
  WriteLn('--- emphasis, MaxNesting 3');
  Write(TMarkdown.ToHtml('*a **b *c **d** c* b** a*', O));
  WriteLn('--- links, MaxNesting 1');
  O.MaxNesting := 1;
  Write(TMarkdown.ToHtml('[a ![b](c.png)](d)', O));

  // The default depth is 64, also for MaxNesting <= 0
  var Deep := StringOfChar('>', 70) + ' x';
  O.MaxNesting := -5;
  var H := TMarkdown.ToHtml(Deep, O);
  WriteLn('--- 70 quotes');
  WriteLn('blockquotes: ', Count('<blockquote>', H), ', text: ', Pos('&gt;&gt;&gt;&gt;&gt;&gt; x', H) > 0);
  H := TMarkdown.ToHtml(Deep);
  WriteLn('blockquotes (default): ', Count('<blockquote>', H));

  // A 4 KiB URL referenced 1,000 times: 19 links fit in 10 times the input (81,040 characters)
  var Source := '[r]: /' + StringOfChar('u', 4096) + sLineBreak + sLineBreak;
  for var I := 1 to 1000 do
    Source := Source + '[r] ';
  H := TMarkdown.ToHtml(Source);
  WriteLn('--- references');
  WriteLn('input: ', Length(Source), ', links: ', Count('<a href=', H), ', as text: ', Count('[r]', H));
  WriteLn('output below 20 times the input: ', Length(H) < 20 * Length(Source));

  // A header of 2,000 columns and 2,000 rows of one cell: 32 rows are padded (63,968 cells)
  var Header := '';
  var Delim := '';
  for var I := 1 to 2000 do
  begin
    Header := Header + '|h';
    Delim := Delim + '|-';
  end;
  Source := Header + '|' + sLineBreak + Delim + '|' + sLineBreak;
  for var I := 1 to 2000 do
    Source := Source + '|x|' + sLineBreak;
  H := TMarkdown.ToHtml(Source);
  WriteLn('--- table padding');
  WriteLn('input: ', Length(Source), ', cells: ', Count('<td', H));

  // Nothing raises: unclosed and stray markers come out as text
  WriteLn('--- malformed');
  Write(TMarkdown.ToHtml('**a [b](c *d ` e ~~f <g | h' + sLineBreak + '|---|' + sLineBreak + '```'));
end.
