program ConsoleLines;

// The glue hands the output on line by line (docs/spec/web.md 4.1): each line once with its
// newline, the rest of a line when `Flush` writes it out or the program ends, text in UTF-8 cut
// anywhere, and standard error the same way.

uses System.SysUtils;

begin
  WriteLn('first');
  Write('partial');
  Flush(Output);
  WriteLn(' line');
  Write('a'#10'b'#10'c');
  WriteLn;
  WriteLn('日本語のテキスト');
  WriteLn(StringOfChar('x', 5000));
  WriteLn(ErrOutput, 'to stderr');
  Write(ErrOutput, 'stderr without a newline');
  Write('last');
end.
