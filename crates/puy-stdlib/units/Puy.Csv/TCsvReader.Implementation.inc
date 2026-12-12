const
  CsvDefaultMaxFields = 10000;
  CsvDefaultMaxFieldLength = 16777216;
  CsvCR = 13;
  CsvLF = 10;

class function TCsvOptions.Default: TCsvOptions;
begin
  Result := System.Default(TCsvOptions);
  Result.Delimiter := ',';
  Result.Quote := '"';
  Result.LineBreak := TCsvLineBreak.clCrLf;
  Result.HasHeader := True;
end;

// EArgumentException for a dialect the reader and the writer cannot keep apart
procedure CsvCheckOptions(const Options: TCsvOptions);
begin
  var Chars: TArray<Char> := [Options.Delimiter, Options.Quote];
  for var C in Chars do
    if (C = #0) or (C = #13) or (C = #10) then
      raise EArgumentException.Create(
        'invalid CSV options: the delimiter and the quote ' +
            'must not be #0, CR or LF'
      );
  if Options.Delimiter = Options.Quote then
    raise EArgumentException.Create(
      'invalid CSV options: the delimiter and the quote ' +
          'must differ'
    );
end;

function CsvMaxFields(const Options: TCsvOptions): Integer;
begin
  Result := Options.MaxFields;
  if Result <= 0 then
    Result := CsvDefaultMaxFields;
end;

function CsvMaxFieldLength(const Options: TCsvOptions): Integer;
begin
  Result := Options.MaxFieldLength;
  if Result <= 0 then
    Result := CsvDefaultMaxFieldLength;
end;

constructor ECsvParseError.Create(const Reason: string; ALine, AColumn: Integer);
begin
  inherited Create(Reason + ' at line ' + IntToStr(ALine) + ', column ' + IntToStr(AColumn));
  FLine := ALine;
  FColumn := AColumn;
end;

procedure TCsvReader.Init(const Options: TCsvOptions);
begin
  CsvCheckOptions(Options);
  FOptions := Options;
  FMaxFields := CsvMaxFields(Options);
  FMaxFieldLength := CsvMaxFieldLength(Options);
  FLineAt := 1;
  FColumnAt := 1;
  FHeaderDone := not Options.HasHeader;
end;

constructor TCsvReader.Create(const S: string);
begin
  inherited Create;
  Init(TCsvOptions.Default);
  InitText(S);
end;

constructor TCsvReader.Create(const S: string; const Options: TCsvOptions);
begin
  inherited Create;
  Init(Options);
  InitText(S);
end;

procedure TCsvReader.InitText(const S: string);
begin
  FText := S;
  FPos := 1;
  // A byte order mark left at the start of the string is not text
  if (Length(S) > 0) and (S[1] = #$FEFF) then
    FPos := 2;
end;

constructor TCsvReader.Create(Stream: TStream);
begin
  inherited Create;
  Init(TCsvOptions.Default);
  InitStream(Stream);
end;

constructor TCsvReader.Create(Stream: TStream; const Options: TCsvOptions);
begin
  inherited Create;
  Init(Options);
  InitStream(Stream);
end;

procedure TCsvReader.InitStream(Stream: TStream);
begin
  if Stream = nil then
    raise EArgumentNilException.Create('the stream of a TCsvReader is nil');
  FStream := TStreamReader.Create(Stream, TEncoding.UTF8, True);
  SetLength(FBuf, 4096);
end;

function TCsvReader.PeekChar: Integer;
begin
  if FStream = nil then
  begin
    if FPos > Length(FText) then
      Exit(-1);
    Exit(Ord(FText[FPos]));
  end;
  if FBufPos >= FBufLen then
  begin
    FBufLen := FStream.Read(FBuf, 0, Length(FBuf));
    FBufPos := 0;
    if FBufLen <= 0 then
    begin
      FBufLen := 0;
      Exit(-1);
    end;
  end;
  Result := Ord(FBuf[FBufPos]);
end;

procedure TCsvReader.Advance;
begin
  var C := PeekChar;
  if C < 0 then
    Exit;
  if FStream = nil then
    Inc(FPos)
  else
    Inc(FBufPos);
  if C = CsvLF then
  begin
    Inc(FLineAt);
    FColumnAt := 1;
  end
  else
    Inc(FColumnAt);
end;

function TCsvReader.ReadRecord(out Fields: TArray<string>): Boolean;
begin
  Fields := nil;
  var Quoted: TArray<Boolean> := nil;
  FQuoted := nil;
  var Delim := Ord(FOptions.Delimiter);
  var Q := Ord(FOptions.Quote);
  // A field may start with a CR that turned out not to end a blank line
  var Lead := '';
  // Blank lines (LF, or CR LF) are not rows
  while True do
  begin
    var C := PeekChar;
    if C < 0 then
      Exit(False);
    if C = CsvLF then
    begin
      Advance;
      Continue;
    end;
    if C = CsvCR then
    begin
      var CrLine := FLineAt;
      Advance;
      if PeekChar = CsvLF then
      begin
        Advance;
        Continue;
      end;
      // The row starts at the CR, a character of its first field
      Lead := #13;
      FLine := CrLine;
      Break;
    end;
    FLine := FLineAt;
    Break;
  end;
  var Count := 0;
  var RowEnded := False;
  while not RowEnded do
  begin
    var FieldLine := FLineAt;
    var FieldColumn := FColumnAt;
    if Lead <> '' then
      FieldColumn := FieldColumn - 1;
    if Count >= FMaxFields then
      raise ECsvParseError.Create(
        'a row has more than ' + IntToStr(FMaxFields) + ' fields',
        FieldLine,
        FieldColumn
      );
    var Text := Lead;
    Lead := '';
    var IsQuoted := (Text = '') and (PeekChar = Q);
    if IsQuoted then
    begin
      Advance;
      while True do
      begin
        var C := PeekChar;
        if C < 0 then
          raise ECsvParseError.Create('unterminated quoted field', FieldLine, FieldColumn);
        Advance;
        if C = Q then
        begin
          if PeekChar = Q then
            Advance
          else
            Break;
        end;
        if Length(Text) >= FMaxFieldLength then
          raise ECsvParseError.Create(
            'a field is longer than ' + IntToStr(FMaxFieldLength) +
                ' characters',
            FieldLine,
            FieldColumn
          );
        Text := Text + string(Char(C));
      end;
      // After the closing quote: a delimiter, the end of the row, or the end of the text
      var C := PeekChar;
      if C = Delim then
        Advance
      else if C < 0 then
        RowEnded := True
      else if C = CsvLF then
      begin
        Advance;
        RowEnded := True;
      end
      else
      begin
        var BadLine := FLineAt;
        var BadColumn := FColumnAt;
        if C = CsvCR then
        begin
          Advance;
          if PeekChar = CsvLF then
          begin
            Advance;
            RowEnded := True;
          end;
        end;
        if not RowEnded then
          raise ECsvParseError.Create(
            'unexpected character after a closing quote',
            BadLine,
            BadColumn
          );
      end;
    end
    else
      while True do
      begin
        var C := PeekChar;
        if C < 0 then
        begin
          RowEnded := True;
          Break;
        end;
        if C = Delim then
        begin
          Advance;
          Break;
        end;
        if C = CsvLF then
        begin
          Advance;
          RowEnded := True;
          Break;
        end;
        Advance;
        if C = CsvCR then
          if PeekChar = CsvLF then
          begin
            Advance;
            RowEnded := True;
            Break;
          end;
        // A quote inside a field that does not start with one is a character of the field
        if Length(Text) >= FMaxFieldLength then
          raise ECsvParseError.Create(
            'a field is longer than ' + IntToStr(FMaxFieldLength) +
                ' characters',
            FieldLine,
            FieldColumn
          );
        Text := Text + string(Char(C));
      end;
    if Count = Length(Fields) then
    begin
      SetLength(Fields, Count * 2 + 4);
      SetLength(Quoted, Count * 2 + 4);
    end;
    Fields[Count] := Text;
    Quoted[Count] := IsQuoted;
    Inc(Count);
  end;
  SetLength(Fields, Count);
  SetLength(Quoted, Count);
  FQuoted := Quoted;
  Result := True;
end;

procedure TCsvReader.ReadHeader;
begin
  if FHeaderDone then
    Exit;
  FHeaderDone := True;
  if not ReadRecord(FHeaders) then
    FHeaders := nil;
end;

function TCsvReader.GetHeaders: TArray<string>;
begin
  ReadHeader;
  Result := FHeaders;
end;

function TCsvReader.ReadRow(out Fields: TArray<string>): Boolean;
begin
  ReadHeader;
  Result := ReadRecord(Fields);
  FHasRow := Result;
  if Result then
    FRow := Fields
  else
    FRow := nil;
end;

function TCsvReader.GetField(const Name: string): string;
begin
  if not FOptions.HasHeader then
    raise EInvalidOperation.Create('TCsvReader.Field needs a header (Options.HasHeader)');
  if not FHasRow then
    raise EInvalidOperation.Create('TCsvReader.Field has no current row');
  if Length(FRow) <> Length(FHeaders) then
    raise ECsvParseError.Create(
      'expected ' + IntToStr(Length(FHeaders)) +
          ' fields but found ' + IntToStr(Length(FRow)),
      FLine,
      1
    );
  for var I := 0 to High(FHeaders) do
    if FHeaders[I] = Name then
      Exit(FRow[I]);
  raise EArgumentException.Create('the CSV header has no column named ''' + Name + '''');
end;
