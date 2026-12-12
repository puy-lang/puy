function DotEnvSpace(C: Char): Boolean;
begin
  Result := (C = ' ') or (C = #9);
end;

function DotEnvKeyStart(C: Char): Boolean;
begin
  Result := ((C >= 'A') and (C <= 'Z')) or ((C >= 'a') and (C <= 'z')) or (C = '_');
end;

function DotEnvKeyChar(C: Char): Boolean;
begin
  Result := DotEnvKeyStart(C) or ((C >= '0') and (C <= '9'));
end;

type
  TDotEnvParser = class(TRefObject)
  private
    FText: string;
    FPos: Integer;
    FEnd: Integer;
    FLine: Integer;
    FLineStart: Integer;
    FExpand: Boolean;
    FEnv: TDotEnv;
    function CrLfAt(Index: Integer): Boolean;
    function LineEndAt(Index: Integer): Boolean;
    procedure Advance;
    procedure SkipSpace;
    procedure SkipLine;
    procedure Fail(const Reason: string);
    function ReadKey: string;
    function ReadEscape: Char;
    function ReadReference(Limit: Integer; Quoted: Boolean): string;
    function ReadText(Limit: Integer; Quote: Char): string;
    function ReadValue: string;
  public
    constructor Create(const S: string; Expand: Boolean);
    function Read: TDotEnv;
  end;

constructor TDotEnvParser.Create(const S: string; Expand: Boolean);
begin
  inherited Create;
  FText := S;
  FPos := 1;
  FEnd := Length(S) + 1;
  FLine := 1;
  FLineStart := 1;
  FExpand := Expand;
  FEnv := TDotEnv.Create;
  if (FPos < FEnd) and (FText[FPos] = #$FEFF) then
    Inc(FPos);
end;

function TDotEnvParser.CrLfAt(Index: Integer): Boolean;
begin
  Result := (Index + 1 < FEnd) and (FText[Index] = #13) and (FText[Index + 1] = #10);
end;

function TDotEnvParser.LineEndAt(Index: Integer): Boolean;
begin
  Result := (Index >= FEnd) or (FText[Index] = #10) or CrLfAt(Index);
end;

procedure TDotEnvParser.Advance;
begin
  if CrLfAt(FPos) then
    Inc(FPos);
  if FText[FPos] = #10 then
  begin
    Inc(FLine);
    FLineStart := FPos + 1;
  end;
  Inc(FPos);
end;

procedure TDotEnvParser.SkipSpace;
begin
  while (FPos < FEnd) and DotEnvSpace(FText[FPos]) do
    Inc(FPos);
end;

procedure TDotEnvParser.SkipLine;
begin
  while not LineEndAt(FPos) do
    Inc(FPos);
  if FPos < FEnd then
    Advance;
end;

procedure TDotEnvParser.Fail(const Reason: string);
begin
  raise EDotEnvParseError.Create(Reason, FLine, FPos - FLineStart + 1);
end;

function TDotEnvParser.ReadKey: string;
begin
  // "export" itself is a key unless followed by horizontal whitespace.
  if (FPos + 6 < FEnd) and (Copy(FText, FPos, 6) = 'export') and
      DotEnvSpace(FText[FPos + 6]) then
  begin
    Inc(FPos, 6);
    SkipSpace;
  end;
  if (FPos = FEnd) or not DotEnvKeyStart(FText[FPos]) then
    Fail('expected a key');
  var Start := FPos;
  repeat
    Inc(FPos);
  until (FPos = FEnd) or not DotEnvKeyChar(FText[FPos]);
  Result := Copy(FText, Start, FPos - Start);
  SkipSpace;
  if (FPos = FEnd) or (FText[FPos] <> '=') then
    Fail('expected ''='' after the key');
  Inc(FPos);
end;

function TDotEnvParser.ReadEscape: Char;
begin
  Result := #0;
  if FPos + 1 >= FEnd then
    Fail('unknown escape sequence');
  case FText[FPos + 1] of
    'n': Result := #10;
    'r': Result := #13;
    't': Result := #9;
    '"', '\', '$': Result := FText[FPos + 1];
  else
    Fail('unknown escape sequence');
  end;
  Inc(FPos, 2);
end;

function TDotEnvParser.ReadReference(Limit: Integer; Quoted: Boolean): string;
begin
  var Start := FPos + 1;
  if Start >= Limit then
  begin
    Inc(FPos);
    Exit('$');
  end;

  var Stop := Start;
  var After: Integer;
  if FText[Start] = '{' then
  begin
    Inc(Start);
    Stop := Start;
    while (Stop < Limit) and not LineEndAt(Stop) do
    begin
      if Quoted and (FText[Stop] = '"') then
        Break;
      if FText[Stop] = '}' then
        Break;
      // An escaped quote is part of the value. It still makes the name invalid.
      if Quoted and (FText[Stop] = '\') and (Stop + 1 < Limit) and
          ((FText[Stop + 1] = '"') or (FText[Stop + 1] = '\')) then
        Inc(Stop);
      Inc(Stop);
    end;
    if (Stop >= Limit) or (FText[Stop] <> '}') then
      Fail('unterminated variable reference');
    if (Stop = Start) or not DotEnvKeyStart(FText[Start]) then
      Fail('invalid variable name in a variable reference');
    for var Index := Start + 1 to Stop - 1 do
      if not DotEnvKeyChar(FText[Index]) then
        Fail('invalid variable name in a variable reference');
    After := Stop + 1;
  end
  else if DotEnvKeyStart(FText[Start]) then
  begin
    repeat
      Inc(Stop);
    until (Stop >= Limit) or not DotEnvKeyChar(FText[Stop]);
    After := Stop;
  end
  else
  begin
    Inc(FPos);
    Exit('$');
  end;
  var Key := Copy(FText, Start, Stop - Start);
  FPos := After;
  if not FEnv.TryGetValue(Key, Result) then
    Result := GetEnvironmentVariable(Key);
end;

function TDotEnvParser.ReadText(Limit: Integer; Quote: Char): string;
begin
  var IsDouble := Quote = '"';
  var IsQuoted := Quote <> #0;
  var Expand := FExpand and (Quote <> '''');
  var Escape: Char;
  var Start := FPos;
  Result := '';
  while (FPos < Limit) and (not IsQuoted or (FText[FPos] <> Quote)) do
  begin
    var C := FText[FPos];
    if (IsDouble and (C = '\')) or (Expand and (C = '$')) or CrLfAt(FPos) then
    begin
      Result := Result + Copy(FText, Start, FPos - Start);
      if IsDouble and (C = '\') then
      begin
        Escape := ReadEscape;
        Result := Result + Escape;
      end
      else if Expand and (C = '$') then
        Result := Result + ReadReference(Limit, IsDouble)
      else
      begin
        Advance;
        Result := Result + #10;
      end;
      Start := FPos;
    end
    else
      Advance;
  end;
  Result := Result + Copy(FText, Start, FPos - Start);
end;

function TDotEnvParser.ReadValue: string;
begin
  var BeforeSpace := FPos;
  SkipSpace;
  if LineEndAt(FPos) then
    Exit('');
  var Quote := FText[FPos];
  if (Quote = '''') or (Quote = '"') then
  begin
    var Line := FLine;
    var Column := FPos - FLineStart + 1;
    Inc(FPos);
    Result := ReadText(FEnd, Quote);
    if FPos = FEnd then
      raise EDotEnvParseError.Create('unterminated quoted value', Line, Column);
    Inc(FPos);
    SkipSpace;
    if not LineEndAt(FPos) and (FText[FPos] <> '#') then
      Fail('unexpected character after a closing quote');
    Exit;
  end;

  var Stop := FPos;
  // Trim the source before expansion so that any whitespace in a replacement is preserved.
  while not LineEndAt(Stop) do
  begin
    if (FText[Stop] = '#') and (Stop > BeforeSpace) and DotEnvSpace(FText[Stop - 1]) then
      Break;
    Inc(Stop);
  end;
  while (Stop > FPos) and DotEnvSpace(FText[Stop - 1]) do
    Dec(Stop);
  if not FExpand then
    Exit(Copy(FText, FPos, Stop - FPos));
  Result := ReadText(Stop, #0);
end;

function TDotEnvParser.Read: TDotEnv;
begin
  while FPos < FEnd do
  begin
    SkipSpace;
    if not LineEndAt(FPos) and (FText[FPos] <> '#') then
    begin
      var Key := ReadKey;
      FEnv.FEntries.AddOrSetValue(Key, ReadValue);
    end;
    SkipLine;
  end;
  Result := FEnv;
end;

class function TDotEnvOptions.Default: TDotEnvOptions;
begin
  Result := System.Default(TDotEnvOptions);
  Result.Serial := TSerialOptions.Default;
  Result.Serial.Naming := TSerialNaming.snUpperSnakeCase;
end;

constructor EDotEnvParseError.Create(const Reason: string; ALine, AColumn: Integer);
begin
  inherited Create(Reason + ' at line ' + IntToStr(ALine) + ', column ' + IntToStr(AColumn));
  FLine := ALine;
  FColumn := AColumn;
end;

constructor TDotEnv.Create;
begin
  inherited Create;
  FEntries := TDictionary<string, string>.Create;
end;

destructor TDotEnv.Destroy;
begin
  FEntries.Free;
  inherited;
end;

class function TDotEnv.Parse(const S: string): TDotEnv;
begin
  Result := Parse(S, TDotEnvOptions.Default);
end;

class function TDotEnv.Parse(const S: string; const Options: TDotEnvOptions): TDotEnv;
begin
  var Parser := TDotEnvParser.Create(S, Options.Expand);
  Result := Parser.Read;
end;

class function TDotEnv.Load(const Path: string): TDotEnv;
begin
  Result := Load(Path, TDotEnvOptions.Default);
end;

class function TDotEnv.Load(const Path: string; const Options: TDotEnvOptions): TDotEnv;
begin
  Result := Parse(TFile.ReadAllText(Path), Options);
end;

function TDotEnv.ContainsKey(const Key: string): Boolean;
begin
  Result := FEntries.ContainsKey(Key);
end;

function TDotEnv.TryGetValue(const Key: string; out Value: string): Boolean;
begin
  Result := FEntries.TryGetValue(Key, Value);
end;

function TDotEnv.GetValue(const Key: string): string;
begin
  TryGetValue(Key, Result);
end;

function TDotEnv.GetKeys: TArray<string>;
begin
  Result := FEntries.Keys.ToArray;
end;

function TDotEnv.GetCount: Integer;
begin
  Result := FEntries.Count;
end;

function DotEnvExists(const Key: string; const Vars: TArray<TEnvironmentVariable>): Boolean;
begin
  for var Entry in Vars do
    if Entry.Name = Key then
      Exit(True);
  // A case-insensitive host can resolve a spelling absent from the snapshot.
  Result := GetEnvironmentVariable(Key) <> '';
end;

procedure TDotEnv.ApplyToEnvironment(Overwrite: Boolean);
begin
  var Vars: TArray<TEnvironmentVariable> := nil;
  if not Overwrite then
    Vars := GetEnvironmentVariables;
  for var Entry in FEntries do
    if Overwrite or not DotEnvExists(Entry.Key, Vars) then
      SetEnvironmentVariable(Entry.Key, Entry.Value);
end;

function TDotEnv.Deserialize<T>: T;
begin
  Result := Deserialize<T>(TDotEnvOptions.Default);
end;

function TDotEnv.Deserialize<T>(const Options: TDotEnvOptions): T;
begin
  Result := System.Default(T);
  var Reader := TDotEnvSerialReader.Create(Self, Options.Serial);
  try
    SerialRead<T>(Reader, Result, DotEnvShapes);
    Reader.Finish;
  except
    if not IsRefCountedObject(Result) then
      FreeIfClass(Result);
    Result := System.Default(T);
    raise;
  end;
end;
