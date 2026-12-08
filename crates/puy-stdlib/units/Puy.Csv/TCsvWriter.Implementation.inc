procedure TCsvWriter.Init(const Options: TCsvOptions);
begin
  CsvCheckOptions(Options);
  FOptions := Options;
end;

constructor TCsvWriter.Create;
begin
  inherited Create;
  Init(TCsvOptions.Default);
end;

constructor TCsvWriter.Create(const Options: TCsvOptions);
begin
  inherited Create;
  Init(Options);
end;

constructor TCsvWriter.Create(Stream: TStream);
begin
  inherited Create;
  Init(TCsvOptions.Default);
  InitStream(Stream);
end;

constructor TCsvWriter.Create(Stream: TStream; const Options: TCsvOptions);
begin
  inherited Create;
  Init(Options);
  InitStream(Stream);
end;

procedure TCsvWriter.InitStream(Stream: TStream);
begin
  if Stream = nil then
    raise EArgumentNilException.Create('the stream of a TCsvWriter is nil');
  FStream := TStreamWriter.Create(Stream);
end;

function TCsvWriter.FieldText(const S: string; ForceQuote: Boolean): string;
begin
  var Quote := ForceQuote;
  var Q := FOptions.Quote;
  if not Quote and (Length(S) > 0) then
    Quote := (S[1] = ' ') or (S[1] = #9) or (S[Length(S)] = ' ') or (S[Length(S)] = #9);
  if not Quote then
    for var C in S do
      if (C = FOptions.Delimiter) or (C = Q) or (C = #13) or (C = #10) then
      begin
        Quote := True;
        Break;
      end;
  if not Quote then
    Exit(S);
  Result := Q;
  for var C in S do
  begin
    if C = Q then
      Result := Result + Q;
    Result := Result + C;
  end;
  Result := Result + Q;
end;

procedure TCsvWriter.WriteFields(const Fields: array of string; const Quote: array of Boolean);
begin
  var Line := '';
  // A row of one empty field is quoted: an empty line is not a row to the reader
  var Single := (Length(Fields) = 1) and (Fields[0] = '');
  for var I := 0 to High(Fields) do
  begin
    if I > 0 then
      Line := Line + FOptions.Delimiter;
    Line := Line + FieldText(Fields[I], Single or ((I <= High(Quote)) and Quote[I]));
  end;
  if FOptions.LineBreak = TCsvLineBreak.clLf then
    Line := Line + #10
  else
    Line := Line + #13#10;
  if FStream <> nil then
    FStream.Write(Line)
  else
    FText := FText + Line;
end;

procedure TCsvWriter.WriteRow(const Fields: array of string);
begin
  WriteFields(Fields, []);
end;

function TCsvWriter.ToString: string;
begin
  Result := FText;
end;
