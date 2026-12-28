program EncodingLatin1;

// ISO-8859-1 preserves every byte, including the C1 controls, and replaces each
// unrepresentable character once, even when it spans two UTF-16 code units.
uses
  System.SysUtils, System.Classes;

begin
  var L := TEncoding.Latin1;
  WriteLn(L.EncodingName, ' ', L.CodePage, ' ', Length(L.GetPreamble), ' ', L.IsSingleByte);
  WriteLn(L = TEncoding.Latin1, ' ', TEncoding.IsStandardEncoding(L));
  var E := TEncoding.GetEncoding(28591);
  var C := L.Clone;
  try
    WriteLn(E.ClassName, ' ', TEncoding.IsStandardEncoding(E), ' ', C.CodePage, ' ',
      TEncoding.IsStandardEncoding(C));
    var B: TBytes;
    SetLength(B, 256);
    for var I := 0 to 255 do
      B[I] := Byte(I);
    var S := E.GetString(B);
    var Back := E.GetBytes(S);
    WriteLn(Length(S), ' ', Length(Back), ' ', L.GetString(B) = S);
    for var I := 0 to 255 do
      if (Ord(S[I + 1]) <> I) or (Back[I] <> I) then
        WriteLn('Mismatch at ', I);
    WriteLn(C.GetString(B, $80, 32) = Copy(S, $81, 32));
    for var X in L.GetBytes('ÿĀ€あ😀' + #$D800 + 'A' + #$DC00) do
      Write(IntToHex(X, 2));
    WriteLn;
    try
      WriteLn(E.GetString(B, 255, 2));
    except
      on Err: EEncodingError do WriteLn(Err.Message);
    end;
    var R := TStreamReader.Create(TBytesStream.Create([$80, 10, $FF]), E, False);
    try
      WriteLn(Ord(R.ReadLine[1]));
      WriteLn(Ord(R.ReadLine[1]));
    finally
      R.Close;
    end;
  finally
    C.Free;
    E.Free;
  end;
end.
