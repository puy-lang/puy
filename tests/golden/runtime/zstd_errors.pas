program ZstdErrors;

// The size limit of the decompression, broken frames, a negative limit and a broken formatted
// dictionary report the specified exceptions.
uses
  System.Classes, System.SysUtils, Puy.Zstd;

procedure Report(const Data: TBytes; MaxOutputSize: Int64);
begin
  try
    var Plain: TBytes;
    ZstdDecompress(Data, Plain, MaxOutputSize);
    WriteLn('ok: ', Length(Plain));
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Data: TBytes;
  SetLength(Data, 1000);
  var Frame: TBytes;
  ZstdCompress(Data, Frame);
  Report(Frame, 1000);
  Report(Frame, 999);
  Report(Frame, 0);
  Report(Frame, -1);

  // The limit counts the bytes of all the frames:
  // two frames of 1000 bytes each fit 2000 bytes, not 1999
  Report(Frame + Frame, 2000);
  Report(Frame + Frame, 1999);

  // The streams check the limit too and write nothing when it is exceeded
  var Sink := TMemoryStream.Create;
  try
    ZstdDecompressStream(TBytesStream.Create(Frame), Sink, 10);
  except
    on E: EZstdError do
      WriteLn(E.ClassName, ': ', E.Message, ' (', Sink.Size, ' written)');
  end;

  Report(nil, 100);
  Report(Copy(Frame, 0, Length(Frame) - 1), 2000);
  var BadMagic := Copy(Frame);
  BadMagic[0] := 0;
  Report(BadMagic, 2000);
  var BadChecksum := Copy(Frame);
  BadChecksum[High(BadChecksum)] := BadChecksum[High(BadChecksum)] xor 1;
  Report(BadChecksum, 2000);
  var BadBlock := Copy(Frame);
  BadBlock[Length(BadBlock) - 6] := $FF;
  Report(BadBlock, 2000);

  // A formatted dictionary (its magic number first) whose tables are cut off
  var Broken: TBytes := [$37, $A4, $30, $EC, $01, $00, $00, $00, $FF, $FF];
  try
    TZstdDictionary.Create(Broken);
  except
    on E: EZstdError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
