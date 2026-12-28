// puy-test: test-fs
program IOUtilsLatin1;

// Read raw bytes that are invalid UTF-8 without losing the C1 control or the final byte.
uses
  System.SysUtils, System.IOUtils;

begin
  TFile.WriteAllBytes('latin1.txt', [$80, $E9, $FF]);
  var S := TFile.ReadAllText('latin1.txt', TEncoding.Latin1);
  WriteLn(Length(S), ' ', Ord(S[1]), ' ', Ord(S[2]), ' ', Ord(S[3]));
end.
