{ TTemplateMemoryLoader }

constructor TTemplateMemoryLoader.Create;
begin
  inherited Create;
  FSources := TDictionary<string, string>.Create;
end;

destructor TTemplateMemoryLoader.Destroy;
begin
  FSources.Free;
  inherited;
end;

function TTemplateMemoryLoader.Add(const Name, Source: string): TTemplateMemoryLoader;
begin
  FSources.AddOrSetValue(Name, Source);
  Result := Self;
end;

function TTemplateMemoryLoader.TryLoad(const Name: string; out Source: string): Boolean;
begin
  Result := FSources.TryGetValue(Name, Source);
end;

{ TTemplateFileLoader }

constructor TTemplateFileLoader.Create(const Root: string);
begin
  inherited Create;
  FRoot := Root;
end;

constructor TTemplateFileLoader.Create(const FS: IFileSystem; const Root: string);
begin
  inherited Create;
  FFileSystem := FS;
  FRoot := Root;
end;

// Whether Name stays under the root on every operating system: parts joined by `/`, none of them
// empty, `.` or `..`, and no `\`, `:` or #0 (a name can come from a variable of a template).
function IsSafeTemplateName(const Name: string): Boolean;
begin
  if Name.IndexOfAny(['\', ':', #0]) >= 0 then
    Exit(False);
  for var Part in Name.Split(['/']) do
    if (Part = '') or (Part = '.') or (Part = '..') then
      Exit(False);
  Result := Name <> '';
end;

function ReadTemplateFile(const FS: IFileSystem; const Path: string): string;
begin
  var Bytes: TArray<Byte> := [];
  var F := FS.OpenFile(Path, TFileOpenMode.omRead);
  try
    while True do
    begin
      var Block := F.Read(65536);
      if Length(Block) = 0 then
        Break;
      Bytes := Bytes + Block;
    end;
  finally
    F.Close;
  end;
  Result := TEncoding.UTF8.GetString(Bytes);
  if (Result <> '') and (Result[1] = #$FEFF) then
    Delete(Result, 1, 1);
end;

// Whether a part of Name before the last is a file, not a directory: then there is no file Name.
function HasFileInside(const FS: IFileSystem; const Root, Name: string): Boolean;
begin
  var At := Name.IndexOf('/');
  while At >= 0 do
  begin
    try
      if FS.GetInfo(Root + Name.Substring(0, At), True).Kind <> TFileKind.fkDirectory then
        Exit(True);
    except
      on EInOutError do
        Exit(False);
    end;
    At := Name.IndexOf('/', At + 1);
  end;
  Result := False;
end;

function TTemplateFileLoader.TryLoad(const Name: string; out Source: string): Boolean;
begin
  Source := '';
  if not IsSafeTemplateName(Name) then
    Exit(False);
  var FS := FFileSystem;
  if FS = nil then
    FS := TFileSystem.Installed;
  if FS = nil then
    FS := TFileSystem.Host;
  var Root := '';
  if FRoot <> '' then
    Root := FRoot + '/';
  var Path := Root + Name;
  try
    Result := FS.GetInfo(Path, True).Kind = TFileKind.fkFile;
    if Result then
      Source := ReadTemplateFile(FS, Path);
  except
    on E: EInOutError do
    begin
      if (E.ErrorKind <> TIOErrorKind.ekNotFound) and not HasFileInside(FS, Root, Name) then
        raise;
      Result := False;
    end;
  end;
end;
