program MarkdownUrls;

// Link and image URLs starting with javascript:, vbscript:, file: or data: (case-insensitive,
// but data:image/png, gif, jpeg and webp) get an empty href or src; AllowUnsafeUrls keeps them.
// URLs are percent-encoded and then escaped.
uses System.SysUtils, Puy.Markdown;

const
  Urls: array[0..12] of string = (
    'javascript:alert(1)',
    'JavaScript:alert(1)',
    'vbscript:msgbox',
    'file:///etc/passwd',
    'data:text/html;base64,PHNjcmlwdD4=',
    'data:image/png;base64,iVBOR',
    'data:image/gif;base64,R0lG',
    'data:image/jpeg;base64,/9j/',
    'data:image/webp;base64,UklG',
    'DATA:IMAGE/PNG;base64,iVBOR',
    'data:image/svg+xml;base64,PHN2Zz4=',
    'https://example.com/a b?q=ä&r="x"',
    'mailto:a@example.com'
  );

begin
  var Unsafe := TMarkdownOptions.Default;
  Unsafe.AllowUnsafeUrls := True;
  for var U in Urls do
  begin
    var Source := '[x](<' + U + '>) ![y](<' + U + '>)';
    WriteLn('--- ', U);
    Write(TMarkdown.ToHtml(Source));
    Write(TMarkdown.ToHtml(Source, Unsafe));
  end;

  WriteLn('--- autolinks');
  Write(TMarkdown.ToHtml('<javascript:alert(1)> <https://example.com> www.example.com'));
  WriteLn('--- reference');
  Write(TMarkdown.ToHtml('[x]' + sLineBreak + sLineBreak + '[x]: javascript:alert(1) "t"'));
end.
