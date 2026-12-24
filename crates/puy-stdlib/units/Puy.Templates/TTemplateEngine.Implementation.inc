{ TTemplateContext }

constructor TTemplateContext.Create;
begin
  inherited Create;
  FIndexes := TDictionary<string, Integer>.Create;
end;

constructor TTemplateContext.Create(const Vars: array of const);
begin
  inherited Create;
  FIndexes := TDictionary<string, Integer>.Create;
  if Length(Vars) mod 2 <> 0 then
    raise EArgumentException.Create('the last variable of the template has no value');
  for var I := 0 to Length(Vars) div 2 - 1 do
  begin
    var Name := Vars[I * 2];
    if (Name.Kind <> TTypeKind.tkUString) and (Name.Kind <> TTypeKind.tkWChar) then
      raise EArgumentException.Create(
        'the name of a variable of the template must be a string, not `' + Name.ToString + '`'
      );
    SetValue(Name.AsString, Vars[I * 2 + 1]);
  end;
end;

destructor TTemplateContext.Destroy;
begin
  FIndexes.Free;
  inherited;
end;

class function TTemplateContext.FromObject<T>(const Data: T): TTemplateContext;
begin
  Result := TTemplateContext.Create;
  Result.FRoot := TValue.From<T>(Data);
end;

procedure TTemplateContext.Add<T>(const Name: string; const Value: T);
begin
  SetValue(Name, TValue.From<T>(Value));
end;

function TTemplateContext.Find(const Name: string; out Value: TValue): Boolean;
begin
  Value := TValue.Empty;
  var I := 0;
  if FIndexes.TryGetValue(Name, I) then
  begin
    Value := TplNormal(FValues[I]);
    Exit(True);
  end;
  if FRoot.IsEmpty then
    Exit(False);
  Result := TplMember(TplNormal(FRoot), Name, Value);
end;

function TTemplateContext.GetValue(const Name: string): TValue;
begin
  Find(Name, Result);
end;

procedure TTemplateContext.SetValue(const Name: string; const Value: TValue);
begin
  var I := 0;
  if FIndexes.TryGetValue(Name, I) then
    FValues[I] := Value
  else
  begin
    FIndexes.Add(Name, Length(FValues));
    FValues := FValues + [Value];
  end;
end;

{ TTemplateEngine }

procedure TTemplateEngine.Init;
begin
  FCache := TDictionary<string, TTemplateCode>.Create;
  FFilters := TDictionary<string, TTemplateUserFilter>.Create;
end;

constructor TTemplateEngine.Create;
begin
  inherited Create;
  Init;
end;

constructor TTemplateEngine.Create(const Root: string);
begin
  inherited Create;
  Init;
  FLoaders := [TTemplateFileLoader.Create(Root)];
end;

constructor TTemplateEngine.Create(const Loaders: array of ITemplateLoader);
begin
  inherited Create;
  Init;
  SetLength(FLoaders, Length(Loaders));
  for var I := 0 to High(Loaders) do
    FLoaders[I] := Loaders[I];
end;

destructor TTemplateEngine.Destroy;
begin
  FCache.Free;
  FFilters.Free;
  inherited;
end;

procedure TTemplateEngine.RegisterFilter(const Name: string; const Filter: TTemplateFilter);
begin
  var F := TTemplateUserFilter.Create;
  F.FName := Name;
  F.FPlain := Filter;
  AddFilter(F);
end;

procedure TTemplateEngine.RegisterFilter(
  const Name: string;
  const Filter: TTemplateArgFilter;
  ArgRequired: Boolean
);
begin
  var F := TTemplateUserFilter.Create;
  F.FName := Name;
  F.FWithArg := Filter;
  F.FArgRequired := ArgRequired;
  AddFilter(F);
end;

procedure TTemplateEngine.AddFilter(const F: TTemplateUserFilter);
begin
  if F.FName = '' then
    raise EArgumentException.Create('the name of a filter is empty');
  for var C in F.FName do
    if not TplIsNameChar(C) then
      raise EArgumentException.Create('invalid name of a filter: `' + F.FName + '`');
  if not Assigned(F.FPlain) and not Assigned(F.FWithArg) then
    raise EArgumentException.Create('the filter `' + F.FName + '` is nil');
  FFilters.AddOrSetValue(F.FName, F);
  // The templates kept refer to the filters they were read with
  FCache.Clear;
end;

function TTemplateEngine.FindCode(const Name: string): TTemplateCode;
begin
  if FCache.TryGetValue(Name, Result) then
    Exit;
  var Source := '';
  for var L in FLoaders do
    if L.TryLoad(Name, Source) then
    begin
      Result := TTplParser.Create(Self, Name).Run(Source);
      FCache.AddOrSetValue(Name, Result);
      Exit;
    end;
  Result := nil;
end;

function TTemplateEngine.GetTemplate(const Name: string): TTemplate;
begin
  var Code := FindCode(Name);
  if Code = nil then
    raise ETemplateNotFound.Create('template `' + Name + '` not found', '', 0, 0);
  Result := TTemplate.CreateFor(Self, Code, Name);
end;

function TTemplateEngine.Parse(const Source, Name: string): TTemplate;
begin
  Result := TTemplate.CreateFor(Self, TTplParser.Create(Self, Name).Run(Source), Name);
end;

function TTemplateEngine.Render(const Name: string; const Vars: array of const): string;
begin
  Result := GetTemplate(Name).Render(TTemplateContext.Create(Vars));
end;

function TTemplateEngine.Render(const Name: string; const Context: TTemplateContext): string;
begin
  Result := GetTemplate(Name).Render(Context);
end;

function TTemplateEngine.Render<T>(const Name: string; const Data: T): string;
begin
  Result := GetTemplate(Name).Render(TTemplateContext.FromObject<T>(Data));
end;

procedure TTemplateEngine.ClearCache;
begin
  FCache.Clear;
end;

{ TTemplate }

constructor TTemplate.CreateFor(
  const AEngine: TTemplateEngine;
  const ACode: TTemplateCode;
  const AName: string
);
begin
  inherited Create;
  FEngine := AEngine;
  FCode := ACode;
  FName := AName;
end;

class function TTemplate.Parse(const Source: string): TTemplate;
begin
  Result := TTemplateEngine.Create.Parse(Source);
end;

function TTemplate.Render: string;
begin
  Result := Render(TTemplateContext.Create);
end;

function TTemplate.Render(const Vars: array of const): string;
begin
  Result := Render(TTemplateContext.Create(Vars));
end;

function TTemplate.Render(const Context: TTemplateContext): string;
begin
  if Context = nil then
    Exit(Render);
  var S := TTplState.Create(FEngine, Context);
  S.RenderCode(TTplCode(FCode));
  Result := S.FOut.ToString;
end;

function TTemplate.Render<T>(const Data: T): string;
begin
  Result := Render(TTemplateContext.FromObject<T>(Data));
end;

class function TTemplate.MarkSafe(const S: string): TValue;
begin
  Result := TplSafe(S);
end;

class function TTemplate.ToText(const Value: TValue): string;
begin
  Result := TplToText(TplNormal(Value));
end;

class function TTemplate.EscapeHtml(const S: string): string;
begin
  Result := TplEscape(S);
end;
