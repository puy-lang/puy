program MarkdownUtf16;

// A lone surrogate (high or low, anywhere in the input) becomes U+FFFD; surrogate pairs and
// other non-ASCII text go through unchanged; an empty input gives an empty output.
uses System.SysUtils, Puy.Markdown;

procedure Show(const Title, Source: string);
begin
  var H := TMarkdown.ToHtml(Source);
  Write('--- ', Title, ': ', H);
  var Bad := 0;
  for var C in H do
    if (Ord(C) = $FFFD) then
      Inc(Bad);
  WriteLn('U+FFFD: ', Bad);
end;

begin
  Show('high', 'a ' + #$D800 + ' b');
  Show('low', '*' + #$DC00 + '*');
  Show('reversed pair', '# ' + #$DE00 + #$D83D);
  Show('pair', '**😀** 日本語 `é`');
  Show('in url', '[x](/' + #$D800 + ')');
  Show('at end', 'x' + #$D800);
  WriteLn('empty: [', TMarkdown.ToHtml(''), ']');
end.
