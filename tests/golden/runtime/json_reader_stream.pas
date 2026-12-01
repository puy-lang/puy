program JsonReaderStream;

// Streams read bounded chunks, validate UTF-8, and report positions in decoded UTF-16 units.
uses System.Classes, System.SysUtils, System.JSON.Types, System.JSON.Readers;

type
  TShortStream = class(TBytesStream)
  public
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

function TShortStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if Count > 2 then
    Count := 2;
  Result := inherited Read(Buffer, Offset, Count);
end;

procedure ReadAll(const Name: string; const R: TJsonTextReader);
begin
  try
    while R.Read do
      if R.Text <> '' then
        WriteLn(Name, ': ', R.Text, ' @', R.Line, ':', R.Column, ':', R.Offset, R.Path);
    WriteLn(Name, ': end @', R.Line, ':', R.Column, ':', R.Offset);
  except
    on E: EJSONParseException do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message, ' @', E.Offset, E.Path);
  end;
end;

procedure CheckBytes(const Name: string; const B: TBytes; Limit: Int64 = 0);
begin
  var Options := TJSONParseOptions.Default;
  Options.MaxBytes := Limit;
  var S := TShortStream.Create(B);
  ReadAll(Name, TJsonTextReader.Create(S, Options));
end;

begin
  var B := TEncoding.Default.GetBytes('x'#$FEFF'["é😀",'#13#10'true]');
  var S := TShortStream.Create(B);
  S.Position := 1;
  var R := TJsonTextReader.Create(S);
  ReadAll('short reads', R);
  R := nil;
  WriteLn('stream remains open: ', S.Size = Length(B));

  var LongStream := TBytesStream.Create(TEncoding.Default.GetBytes('[' + StringOfChar(' ', 5000) + ']'));
  R := TJsonTextReader.Create(LongStream);
  WriteLn('chunk: ', LongStream.Position, ' ', R.Read, ' ', LongStream.Position);
  WriteLn('remaining: ', R.Read, ' ', R.Read, ' ', LongStream.Position);

  B := TEncoding.Default.GetBytes('"é😀"');
  CheckBytes('exact limit', B, 8);
  CheckBytes('next byte', B, 7);
  CheckBytes('middle of scalar', B, 5);
  CheckBytes('limit includes BOM', [$EF, $BB, $BF, $31], 3);
  CheckBytes('bad lead', [$5B, $FF, $5D]);
  CheckBytes('bad continuation', [$22, $E2, $82, $41]);
  CheckBytes('overlong', [$22, $E0, $80, $80, $22]);
  CheckBytes('surrogate', [$22, $ED, $A0, $80, $22]);
  CheckBytes('out of range', [$22, $F4, $90, $80, $80, $22]);
  CheckBytes('truncated', [$22, $F0, $90, $80]);
  CheckBytes('decoded offset', [$5B, $22, $F0, $9F, $98, $80, $22, $2C, $FF, $5D]);

  var Options := TJSONParseOptions.Default;
  Options.MaxBytes := 1;
  R := TJsonTextReader.Create('"é"', Options);
  ReadAll('string ignores limit', R);
  var TextStream := TBytesStream.Create([$22, $FF, $22]);
  var T := TStreamReader.Create(TextStream);
  R := TJsonTextReader.Create(T, Options);
  ReadAll('text reader replaces invalid UTF-8', R);
  R := nil;
  WriteLn('text reader remains open: ', T.BaseStream = TextStream, ' ', T.Read);
  T := TStreamReader.Create(TStringStream.Create(#$FEFF'[1]'), False);
  ReadAll('text reader BOM', TJsonTextReader.Create(T));

  try
    var Missing: TStream := nil;
    TJsonTextReader.Create(Missing);
  except
    on E: EArgumentException do
      WriteLn(E.Message);
  end;
  try
    var Missing: TTextReader := nil;
    TJsonTextReader.Create(Missing);
  except
    on E: EArgumentException do
      WriteLn(E.Message);
  end;
end.
