program FormatTrimPaths;

// The paths of `Format` and `Trim` that read strings in place (semantics.md 5.3): arguments
// past the few kept on the stack, strings of either width as the format and as `%s`, a
// `UTF8String` cut by a precision, integers of each width in `d` / `u` / `x`, a long result
// followed by a short one (the buffers used again), and `Trim` of one-byte and UTF-16 strings.

uses System.SysUtils;

var
  S: string;
  U: UTF8String;
  B: ShortInt;
  W: SmallInt;
  L: Int64;
begin
  WriteLn(Format('%d|%s|%x|%u|%s|%5d|%-5d|%.3s|%s|%d|%s', [1, 'two', 255, 4, 'Z', 6, 7,
    'eighth', 'nine', 10, 'eleven']));
  WriteLn(Format('%1:s %0:s %1:s %2:d %3:d %4:d %5:d %6:d %7:d %8:d %9:d',
    ['a', 'b', 2, 3, 4, 5, 6, 7, 8, 9]));
  WriteLn(Format('[%s] [%6s] [%-6s] [%.2s]', ['日本語', '日本', 'αβ', 'ÄÖÜ']));
  WriteLn(Format('日本 %d 語 %s', [42, 'x']));
  U := 'héllo wörld';
  WriteLn(Format('[%s] [%.4s] [%.0s]', [U, U, U]));
  B := -1;
  W := -2;
  L := Low(Int64);
  WriteLn(Format('%x %x %x %u', [B, W, L, B]));
  WriteLn(Format('%d %.25d %x', [L, L, High(Int64)]));
  WriteLn(Format('[%*d] [%-*d] [%.*d]', [6, 12, 6, 12, 5, 12]));
  S := Format('%5000d', [1]);
  WriteLn(Length(S), ' ', Copy(S, 4995, 6), '|');
  WriteLn(Format('%6d', [123456]), Format('%6d', [-7]));
  try
    Format('日本 %d', ['x']);
  except
    on E: EConvertError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn('[', Trim('  ab c  '), '] [', TrimLeft('  ab  '), '] [', TrimRight('  ab  '), ']');
  WriteLn('[', Trim('  日本 語 '), '] [', Trim(' 日本'), '] [', Trim('日本'), ']');
  WriteLn('[', Trim(#9' ascii in a wide 日 '), '] [', Trim('   '), '] [', Trim(''), ']');
  S := StringOfChar(' ', 40) + StringOfChar('x', 40) + ' ';
  WriteLn(Length(Trim(S)), ' ', Length(TrimLeft(S)), ' ', Length(TrimRight(S)));
end.
