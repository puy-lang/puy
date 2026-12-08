program MarkdownEscape;

// TMarkdown.ToHtml escapes raw HTML by default (an HTML block becomes a paragraph of its text,
// inline tags become text) and passes it through unchanged with AllowRawHtml, where the GFM tag
// filter still escapes the `<` of the filtered elements. Text, code and attribute values escape
// `&`, `<`, `>` and `"`.
uses System.SysUtils, Puy.Markdown;

procedure Show(const Title, Source: string; const Options: TMarkdownOptions);
begin
  WriteLn('--- ', Title);
  Write(TMarkdown.ToHtml(Source, Options));
end;

begin
  var D := TMarkdownOptions.Default;
  var Raw := TMarkdownOptions.Default;
  Raw.AllowRawHtml := True;

  Show('html block', '<div onclick="x()">' + sLineBreak + '*hi*' + sLineBreak + '</div>', D);
  Show('inline tags', 'a <b>bold</b> <!-- note --> & <x y="1">', D);
  Show('script block', '<script>alert(1)</script>', D);
  Show('text', 'Tom & "Jerry" <3 &copy; &#65; &bogus;', D);
  Show('code', '`<a href="x">`' + sLineBreak + sLineBreak + '```html' + sLineBreak + '<p>&amp;</p>' + sLineBreak + '```', D);
  Show('attributes', '[link](/a?b="c"&d=e ''t"itle&<>'')' + sLineBreak + sLineBreak + '![a "b" <c>](x.png)', D);

  Show('raw html block', '<div onclick="x()">' + sLineBreak + '*hi*' + sLineBreak + '</div>', Raw);
  Show('raw inline tags', 'a <b>bold</b> <!-- note -->', Raw);
  Show('raw tag filter', '<script>alert(1)</script>' + sLineBreak + sLineBreak + 'x <iframe src="y"></iframe> <style>', Raw);

  var NoGfm := Raw;
  NoGfm.Gfm := False;
  Show('raw without gfm', '<script>alert(1)</script>', NoGfm);

  // The overload without options is the default options
  WriteLn('--- default');
  Write(TMarkdown.ToHtml('<b>x</b>'));
end.
