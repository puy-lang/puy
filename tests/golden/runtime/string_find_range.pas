program StringFindRange;

// TStringHelper.IndexOf with a start (and a count) and PosEx search the range in place
// (docs/spec/stdlib/System/TStringHelper.md): one-byte and UTF-16 strings and values in every
// pairing, a match ending at the range's last character, one crossing the range's end, and
// counting every match by searching on from the previous one.

uses
  System.StrUtils;

var
  S: string;
  I, P, N: Integer;
begin
  // One-byte string, one-byte value
  WriteLn('abcabc'.IndexOf('bc', 2), ' ', 'abcabc'.IndexOf('bc', 3, 3), ' ',
    'abcabc'.IndexOf('bc', 3, 2), ' ', 'abcabc'.IndexOf('abc', 1, 5));
  // One-byte string, UTF-16 value: never found
  WriteLn('abcabc'.IndexOf('bé', 1), ' ', PosEx('é', 'abcabc', 2));
  // UTF-16 string, one-byte value
  WriteLn('éabéab'.IndexOf('ab', 2), ' ', 'éabéab'.IndexOf('ab', 2, 4), ' ',
    'éabéab'.IndexOf('ab', 3, 2), ' ', PosEx('ab', 'éabéab', 3));
  // UTF-16 string, UTF-16 value
  WriteLn('aébaéb'.IndexOf('éb', 2), ' ', 'aébaéb'.IndexOf('éb', 3, 2), ' ',
    'aébaéb'.IndexOf('éb', 3, 3), ' ', PosEx('éb', 'aébaéb', 6));
  // Every match, searched on from the one before
  S := '';
  for I := 1 to 1000 do
    S := S + '<td>x</td>';
  N := 0;
  P := PosEx('<td', S, 1);
  while P > 0 do
  begin
    Inc(N);
    P := PosEx('<td', S, P + 3);
  end;
  WriteLn(N, ' ', S.IndexOf('</td>', Length(S) - 5), ' ', S.IndexOf('</td>', Length(S) - 4));
end.
