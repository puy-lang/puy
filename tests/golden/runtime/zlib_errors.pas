program ZLibErrors;

// Malformed DEFLATE codes, broken wrappers and trailers report the specified exception.
uses
  System.Classes, System.SysUtils, System.ZLib;

procedure Report(const Data: TBytes; Bits: Integer);
begin
  var Decoder := TZDecompressionStream.Create(TBytesStream.Create(Data), Bits);
  var Buffer: TBytes;
  SetLength(Buffer, 64);
  try
    while Decoder.Read(Buffer, Length(Buffer)) > 0 do
    begin
    end;
    WriteLn('unexpected success');
  except
    on E: EZDecompressionError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  Report([$07], -15); // Reserved block type.
  Report([$1B, $03], -15); // Reserved fixed literal/length code 286.
  Report([$05, $00, $00, $00], -15); // Empty dynamic code-length alphabet.
  Report([$03, $02], -15); // Length 3, distance 1, before any literal.
  Report([$78, $9C, $03, $00, $00, $00, $00, $00], 15); // Empty stream, incorrect Adler-32.
  Report([$78, $9C, $03, $00], 15); // Missing Adler-32.
  Report([$01, $00, $00, $00, $00], -15); // Stored length and its complement disagree.
  Report([$78, $20], 15); // Preset dictionary flag with a valid header check.
  Report([$78, $9D], 15); // Bad zlib header check.
  Report([$1F, $8B, 8, $20], 31); // Reserved gzip flags.
  Report([$1F, $8B, 8, 0, 0, 0, 0, 0, 0, 255, 3, 0, 0, 0, 0, 0, 1, 0, 0, 0], 31);
  Report([], 31); // Unlike EOF after a complete member, initial EOF is an error.
  var InvalidWindows: TArray<Integer> := [0, 7, 16, -16, 23, 32, Low(Integer)];
  for var Bits in InvalidWindows do
    try
      var Decoder := TZDecompressionStream.Create(TMemoryStream.Create, Bits);
      WriteLn('unexpected success: ', Decoder.ClassName);
    except
      on E: EArgumentException do
        WriteLn(Bits, ' ', E.ClassName, ': ', E.Message);
    end;
end.
