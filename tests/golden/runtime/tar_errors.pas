program TarErrors;

// Broken archives, limits and misuse (spec/stdlib/Puy.Tar/README.md 4, 6): each is an ETarError
// that says what is wrong, and the reader or the writer does not go on after it.
uses
  Puy.Tar,
  System.Classes,
  System.SysUtils,
  System.ZLib;

function Bytes(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

// The archive of one file of 600 bytes
function Sample: TBytes;
begin
  var S := TBytesStream.Create;
  var W := TTarWriter.Create(S);
  var E := Default(TTarEntry);
  E.Name := 'file';
  E.Size := 600;
  W.AddEntry(E, TStringStream.Create(StringOfChar('x', 600)));
  W.Close;
  Result := Copy(S.Bytes, 0, Integer(S.Size));
end;

// Writes the right checksum into the header at Offset
procedure Seal(var Archive: TBytes; Offset: Integer);
begin
  var Sum := 0;
  for var I := 0 to 511 do
    if (I >= 148) and (I < 156) then
      Inc(Sum, 32)
    else
      Inc(Sum, Archive[Offset + I]);
  for var I := 153 downto 148 do
  begin
    Archive[Offset + I] := Byte(Ord('0') + (Sum and 7));
    Sum := Sum shr 3;
  end;
end;

procedure ReadAll(const Title: string; Source: TStream; MaxSize: Int64 = 0; MaxCount: Int64 = 0);
begin
  Write(Title, ': ');
  var R := TTarReader.Create(Source);
  R.MaxTotalSize := MaxSize;
  R.MaxEntryCount := MaxCount;
  try
    while R.Next do
    begin
      var Sink := TBytesStream.Create;
      Sink.CopyFrom(R.Content);
      Write(R.Entry.Name, ' ', Sink.Size, ', ');
    end;
    WriteLn('ok');
  except
    on E: Exception do
    begin
      WriteLn(E.ClassName, ': ', E.Message);
      try
        R.Next;
        WriteLn('  went on');
      except
        on E2: ETarError do
          WriteLn('  then: ', E2.Message);
      end;
    end;
  end;
end;

procedure ReadBytes(const Title: string; const Archive: TBytes);
begin
  ReadAll(Title, TBytesStream.Create(Archive));
end;

// An archive with one extended header of Data
function Extended(const Data: string): TBytes;
begin
  Result := Sample;
  Result[156] := Ord('x');
  var B := Bytes(Data);
  var Digits := IntToStr(Length(B) div 8) + IntToStr(Length(B) mod 8);
  for var I := 124 to 134 do
    Result[I] := Ord('0');
  for var I := 1 to Length(Digits) do
    Result[134 - Length(Digits) + I] := Ord(Digits[I]);
  Seal(Result, 0);
  SetLength(Result, 1024);
  for var I := 512 to 1023 do
    Result[I] := 0;
  for var I := 0 to High(B) do
    Result[512 + I] := B[I];
  Result := Result + Sample;
end;

procedure Try_(const Title: string; const Action: TProc);
begin
  try
    Action();
    WriteLn(Title, ': ok');
  except
    on E: Exception do
      WriteLn(Title, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Good := Sample;
  ReadBytes('good', Good);
  ReadBytes('cut in a header', Copy(Good, 0, 100));
  ReadBytes('cut in the content', Copy(Good, 0, 700));
  ReadBytes('cut in the padding', Copy(Good, 0, 1200));
  ReadBytes('not a tar', Bytes(StringOfChar('t', 1000)));
  var Bad := Copy(Good, 0, Length(Good));
  Bad[0] := Ord('F');
  ReadBytes('checksum', Bad);
  Bad := Copy(Good, 0, Length(Good));
  Bad[130] := Ord('9');
  Seal(Bad, 0);
  ReadBytes('number', Bad);
  Bad := Copy(Good, 0, Length(Good));
  // -1 in base 256
  for var I := 124 to 135 do
    Bad[I] := $FF;
  Seal(Bad, 0);
  ReadBytes('negative size', Bad);
  Bad := Copy(Good, 0, Length(Good));
  Bad[124] := $80;
  Bad[125] := 1;
  Seal(Bad, 0);
  ReadBytes('huge size', Bad);
  Bad := Copy(Good, 0, Length(Good));
  Bad[156] := Ord('S');
  Seal(Bad, 0);
  ReadBytes('sparse', Bad);
  var Block: TBytes;
  SetLength(Block, 512);
  ReadBytes('one block of zeros', Block + Good);

  ReadBytes('record length', Extended('99 path=a'#10));
  ReadBytes('record without =', Extended('7 path'#10));
  ReadBytes('record without its end', Extended('9 path=ab'));
  ReadBytes('record size', Extended('11 size=-5'#10));
  ReadBytes('record time', Extended('12 mtime=1x'#10));
  ReadBytes('record NUL', Extended('11 path=a'#0#10));
  ReadBytes('sparse of pax', Extended('22 GNU.sparse.major=1'#10));
  ReadBytes('record alone', Copy(Extended('10 path=a'#10), 0, 1024));
  Bad := Extended('10 path=a'#10);
  // 2 MiB
  Bad[127] := Ord('1');
  Seal(Bad, 0);
  ReadBytes('large extended header', Bad);

  // From a stream that cannot seek, and one that is broken itself after the end mark
  var Zipped: TBytes;
  var Sink := TBytesStream.Create;
  var Gzip := TZCompressionStream.Create(Sink, TZCompressionLevel.zcDefault, 31);
  Gzip.WriteBuffer(Good, Length(Good));
  Gzip.Close;
  Zipped := Copy(Sink.Bytes, 0, Integer(Sink.Size));
  ReadAll('gzip', TZDecompressionStream.Create(TBytesStream.Create(Zipped), 31));
  Zipped[High(Zipped) - 6] := Zipped[High(Zipped) - 6] xor 1;
  ReadAll('gzip checksum', TZDecompressionStream.Create(TBytesStream.Create(Zipped), 31));

  ReadAll('size limit', TBytesStream.Create(Good), 599);
  ReadAll('at the size limit', TBytesStream.Create(Good), 600, 1);
  var Two := Copy(Good, 0, 1536) + Good;
  ReadAll('count limit', TBytesStream.Create(Two), 0, 1);
  Try_(
    'negative limit',
    procedure
    begin
      TTarReader.Create(TBytesStream.Create).MaxTotalSize := -1;
    end
  );
  Try_(
    'nil source',
    procedure
    begin
      TTarReader.Create(nil);
    end
  );

  // The writer
  var Dest := TBytesStream.Create;
  var W := TTarWriter.Create(Dest);
  var E := Default(TTarEntry);
  Try_(
    'no name',
    procedure
    begin
      W.AddEntry(E);
    end
  );
  E.Name := 'a'#0'b';
  Try_(
    'NUL in the name',
    procedure
    begin
      W.AddEntry(E);
    end
  );
  E.Name := 'a/';
  Try_(
    'a file named as a directory',
    procedure
    begin
      W.AddEntry(E);
    end
  );
  E.Name := 'a';
  E.Kind := TTarEntryKind.SymLink;
  Try_(
    'no target',
    procedure
    begin
      W.AddEntry(E);
    end
  );
  E.Kind := TTarEntryKind.Other;
  Try_(
    'other',
    procedure
    begin
      W.AddEntry(E);
    end
  );
  E.Kind := TTarEntryKind.RegularFile;
  E.Size := 4;
  Try_(
    'no data',
    procedure
    begin
      W.AddEntry(E);
    end
  );
  Try_(
    'data of unknown size',
    procedure
    begin
      W.Add(TZDecompressionStream.Create(TBytesStream.Create), 'z');
    end
  );
  WriteLn('nothing written: ', Dest.Size);
  Try_(
    'short data',
    procedure
    begin
      W.AddEntry(E, TStringStream.Create('abc'));
    end
  );
  Try_(
    'after an error',
    procedure
    begin
      W.Add(Bytes('b'), 'b');
    end
  );
  // No end mark: what was written does not read as a whole archive
  W.Close;
  ReadBytes('left by the error', Copy(Dest.Bytes, 0, Integer(Dest.Size)));
  Try_(
    'closed',
    procedure
    begin
      W.Add(Bytes('b'), 'b');
    end
  );
end.
