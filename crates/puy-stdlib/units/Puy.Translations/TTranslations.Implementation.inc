const
  // The operations of TrInfo and TrSelect (docs/spec/bytecode.md 2.27).
  TrInfoResolve = 0;
  TrInfoPath = 1;
  TrInfoLanguages = 2;
  TrInfoCurrent = 3;
  TrInfoDefault = 4;
  TrInfoLoad = 5;
  TrSelectDefault = 0;
  TrSelectTask = 1;
  TrSelectRestore = 2;

constructor ETranslationError.Create(const Msg, FileName: string; Line, Column: Integer);
begin
  inherited Create(Msg);
  FFileName := FileName;
  FLine := Line;
  FColumn := Column;
end;

// The ETranslationError of the parse error Error ('line:column: message') of FileName.
function ParseError(const Error, FileName: string): ETranslationError;
begin
  var First := Pos(':', Error);
  var Rest := Copy(Error, First + 1, MaxInt);
  var Line := StrToIntDef(Copy(Error, 1, First - 1), 0);
  var Column := StrToIntDef(Copy(Rest, 1, Pos(':', Rest) - 1), 0);
  if FileName = '' then
    Result := ETranslationError.Create(Error, FileName, Line, Column)
  else
    Result := ETranslationError.Create(FileName + ':' + Error, FileName, Line, Column);
end;

// The ETranslationError of the error of a translation among the files of the package (TrInfoLoad:
// the name, the line, the column and the message on four lines; the line is 0 when the file
// cannot be read).
function LoadError(const Error: string): ETranslationError;
begin
  var Parts := Error.Split([#10]);
  var Name := Parts[0];
  var Line := StrToIntDef(Parts[1], 0);
  var Column := StrToIntDef(Parts[2], 0);
  if Line = 0 then
    Result := ETranslationError.Create(Name + ': ' + Parts[3], Name, 0, 0)
  else
    Result := ETranslationError.Create(
      Name + ':' + Parts[1] + ':' + Parts[2] + ': ' + Parts[3],
      Name,
      Line,
      Column
    );
end;

// Parses the translations Language resolves to, if they are not parsed yet: those among the files
// of the packages ([translations]), then the file of the registration.
class procedure TTranslations.Activate(const Language: string);
begin
  if Language = '' then
    Exit;
  var Loaded := TrInfo(TrInfoLoad, Language);
  if Loaded <> '' then
    raise LoadError(Loaded);
  var Path := TrInfo(TrInfoPath, Language);
  if Path = '' then
    Exit;
  var Tag := TrInfo(TrInfoResolve, Language);
  var Text: string;
  try
    Text := TEncoding.UTF8Strict.GetString(TFile.ReadAllBytes(Path));
  except
    on E: EInOutError do
      raise ETranslationError.Create(Path + ': ' + E.Message, Path, 0, 0);
    on E: EEncodingError do
      raise ETranslationError.Create(Path + ': ' + E.Message, Path, 0, 0);
  end;
  var Error := TrRegister(Tag, Path, Text, True);
  if Error <> '' then
    raise ParseError(Error, Path);
end;

class procedure TTranslations.LoadDirectory(const Path: string);
begin
  var Files := TDirectory.GetFiles(Path);
  TArray.Sort<string>(Files);
  for var F in Files do
    if SameText(TPath.GetExtension(F), '.po') then
      TrRegister(TPath.GetFileNameWithoutExtension(F), F, '', False);
end;

class procedure TTranslations.LoadFile(const Path: string; const Language: string);
begin
  var Tag := Language;
  if Tag = '' then
    Tag := TPath.GetFileNameWithoutExtension(Path);
  if Tag = '' then
    raise EArgumentException.Create(
      'the language of translation file ''' + Path +
          ''' is empty'
    );
  TrRegister(Tag, Path, '', False);
end;

class procedure TTranslations.LoadText(const Language, Text: string);
begin
  if Language = '' then
    raise EArgumentException.Create('the language of a translation is empty');
  var Error := TrRegister(Language, '', Text, True);
  if Error <> '' then
    raise ParseError(Error, '');
end;

class function TTranslations.Languages: TArray<string>;
begin
  var All := TrInfo(TrInfoLanguages, '');
  if All = '' then
    Exit(nil);
  Result := All.Split([#10]);
end;

class function TTranslations.SystemLanguages: TArray<string>;
begin
  Result := PreferredLanguages;
end;

class function TTranslations.IsAvailable(const Language: string): Boolean;
begin
  Result := TrInfo(TrInfoResolve, Language) <> '';
end;

class function TTranslations.GetDefaultLanguage: string;
begin
  Result := TrInfo(TrInfoDefault, '');
end;

class procedure TTranslations.SetDefaultLanguage(const Value: string);
begin
  Activate(Value);
  TrSelect(TrSelectDefault, Value, 0);
end;

class function TTranslations.CurrentLanguage: string;
begin
  Result := TrInfo(TrInfoCurrent, '');
end;

class procedure TTranslations.WithLanguage(const Language: string; const Proc: TProc);
begin
  Activate(Language);
  var Token := TrSelect(TrSelectTask, Language, 0);
  try
    Proc();
  finally
    TrSelect(TrSelectRestore, '', Token);
  end;
end;

class function TTranslations.WithLanguage<T>(const Language: string; const Fn: TFunc<T>): T;
begin
  Activate(Language);
  var Token := TrSelect(TrSelectTask, Language, 0);
  try
    Result := Fn();
  finally
    TrSelect(TrSelectRestore, '', Token);
  end;
end;

// Whether S is a language tag Negotiate looks up: letters, digits, '-' and '_'.
function IsTag(const S: string): Boolean;
begin
  if S = '' then
    Exit(False);
  for var C in S do
    if not (((C >= 'A') and (C <= 'Z')) or ((C >= 'a') and (C <= 'z')) or
        ((C >= '0') and (C <= '9')) or (C = '-') or (C = '_')) then
      Exit(False);
  Result := True;
end;

// The quality of the parameters of an Accept-Language item ('q=0.8'), in thousandths: 1000
// without one, -1 when it cannot be read ('0', '0.ddd', '1', '1.000' with up to 3 decimals).
function Quality(const Params: TArray<string>): Integer;
begin
  Result := 1000;
  for var I := 1 to High(Params) do
  begin
    var P := Params[I].Trim;
    if (Length(P) < 2) or not SameText(Copy(P, 1, 2), 'q=') then
      Continue;
    var V := Copy(P, 3, MaxInt);
    if (V = '') or ((V[1] <> '0') and (V[1] <> '1')) then
      Exit(-1);
    var Q := (Ord(V[1]) - Ord('0')) * 1000;
    if Length(V) > 1 then
    begin
      if (V[2] <> '.') or (Length(V) > 5) then
        Exit(-1);
      var Scale := 100;
      for var K := 3 to Length(V) do
      begin
        if (V[K] < '0') or (V[K] > '9') then
          Exit(-1);
        Q := Q + (Ord(V[K]) - Ord('0')) * Scale;
        Scale := Scale div 10;
      end;
    end;
    if Q > 1000 then
      Exit(-1);
    Result := Q;
  end;
end;

class function TTranslations.Negotiate(
  const AcceptLanguage: string;
  const Fallback: string
): string;
type
  TItem = record
    Tag: string;
    Q: Integer;
  end;
begin
  var Items := TList<TItem>.Create;
  try
    for var Part in AcceptLanguage.Split([',']) do
    begin
      var Params := Part.Split([';']);
      if Length(Params) = 0 then
        Continue;
      var Item := Default(TItem);
      Item.Tag := Params[0].Trim;
      Item.Q := Quality(Params);
      if not IsTag(Item.Tag) or (Item.Q <= 0) then
        Continue;
      // Insert after the items of the same or a higher quality (in the order written)
      var At := Items.Count;
      while (At > 0) and (Items[At - 1].Q < Item.Q) do
        Dec(At);
      Items.Insert(At, Item);
    end;
    for var Item in Items do
    begin
      var Tag := TrInfo(TrInfoResolve, Item.Tag);
      if Tag <> '' then
        Exit(Tag);
    end;
    Result := Fallback;
  finally
    Items.Free;
  end;
end;

function TrN(const Singular, Plural: string; N: Int64): string;
begin
  Result := TrPlural('', False, Singular, Plural, N);
end;

function TrN(const Context, Singular, Plural: string; N: Int64): string;
begin
  Result := TrPlural(Context, True, Singular, Plural, N);
end;
