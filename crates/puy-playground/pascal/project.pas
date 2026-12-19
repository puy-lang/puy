// The export and the import of the projects of the Playground (docs/spec/playground.md 8): the
// Playground compiles this program once (`puy_compile_tool`) and runs it in a VM of its own for
// each export or import. The page calls one of the functions below with `run.call` and the
// program ends once it answered.
//
//   export(project)  the zip of a project: playground.json, puy.toml, src/, data/, web/ (the
//                    pages) and dist/ (the output of web and the page that opens from file://)
//   import(zip)      the manifest of a zip (playground.json): the program then waits for
//   restore()        the sources, the data and the pages the manifest lists, read from the zip
//   stop()           ends the program without restoring (the page refused the paths)
//   zip(files)       the zip of a list of [path, bytes] (the Build of `web`; 10)
//
// The page checks the paths of the manifest between import and restore (playground.js's
// projectPathError, docs/spec/playground.md 8.5). The restore extracts the files with
// TZipFile.Extract, whose checks of the names keep them under the directory given
// (spec/stdlib/System.Zip/README.md 7), to the file system in memory the run has, and reads them
// back.
program Project;

uses
  Puy.Browser,
  System.Classes,
  System.IOUtils,
  System.JSON,
  System.SysUtils,
  System.Zip;

const
  // The format of playground.json this Playground writes, the newest it reads (2 has "web")
  ManifestFormat = 2;
  ManifestName = 'playground.json';
  // Where the import extracts the files, in the file system of the run
  ExtractRoot = '/import';

type
  EManifest = class(Exception);

var
  // The zip that import read and the paths of its manifest, for restore
  Opened: TZipFile;
  OpenedSources, OpenedData, OpenedWeb: TArray<string>;

// The bytes of a value JavaScript passed as a Uint8Array.
function BytesOf(const V: TJSONValue; const What: string): TBytes;
begin
  if not (V is TJSONBytes) then
    raise EArgumentException.Create(What + ' is not bytes');
  Result := TJSONBytes(V).Bytes;
end;

// The string `Key` of the manifest, or an error that names it.
function ManifestString(const M: TJSONObject; const Key: string): string;
begin
  var V := M.GetValue(Key);
  if not (V is TJSONString) then
    raise EManifest.Create('invalid ' + ManifestName + ': "' + Key + '" is not a string');
  Result := V.Value;
end;

// The list of paths `Key` of the manifest (the page checks the paths themselves).
function ManifestPaths(const M: TJSONObject; const Key: string): TArray<string>;
begin
  var V := M.GetValue(Key);
  if not (V is TJSONArray) then
    raise EManifest.Create('invalid ' + ManifestName + ': "' + Key + '" is not a list');
  var A := TJSONArray(V);
  SetLength(Result, A.Count);
  for var I := 0 to A.Count - 1 do
  begin
    if not (A[I] is TJSONString) then
      raise EManifest.Create(
        'invalid ' + ManifestName + ': "' + Key + '" has an item that is not a string'
      );
    Result[I] := A[I].Value;
  end;
end;

// The items [path, bytes] of the list `Files` (nil: none).
function FilesOf(const Files: TJSONValue; const What: string): TArray<TJSONArray>;
begin
  if (Files = nil) or (Files is TJSONNull) then
    Exit(nil);
  if not (Files is TJSONArray) then
    raise EArgumentException.Create(What + ' is not a list');
  SetLength(Result, TJSONArray(Files).Count);
  for var I := 0 to High(Result) do
  begin
    var Item := TJSONArray(Files)[I];
    if not (Item is TJSONArray) or (TJSONArray(Item).Count <> 2) or
        not (TJSONArray(Item)[0] is TJSONString) then
      raise EArgumentException.Create(What + ' has an item that is not [path, bytes]');
    Result[I] := TJSONArray(Item);
  end;
end;

// The paths of `Files` as a list of JSON.
function PathsOf(const Files: TArray<TJSONArray>): TJSONArray;
begin
  Result := TJSONArray.Create;
  for var F in Files do
    Result.Add(F[0].Value);
end;

// Adds each [path, bytes] of `Files` to `Zip`.
procedure AddFiles(const Zip: TZipFile; const Files: TArray<TJSONArray>);
begin
  for var F in Files do
    Zip.Add(BytesOf(F[1], F[0].Value), F[0].Value);
end;

// export(project): the zip of `project`, an object with "puy" (the version), "name", "main" (the
// path of the program), "created" (the time, ISO 8601), "puyToml" (bytes), "sources", "data" and
// "web" (the pages; lists of [path, bytes]), and "dist" (a list of [path, bytes], or null).
function ExportProject(const Args: TJSONArray): TJSONValue;
begin
  var P := Args[0] as TJSONObject;
  var Sources := FilesOf(P.GetValue('sources'), 'sources');
  var Data := FilesOf(P.GetValue('data'), 'data');
  var Web := FilesOf(P.GetValue('web'), 'web');
  var Dist := FilesOf(P.GetValue('dist'), 'dist');
  var Manifest := TJSONObject.Create;
  Manifest.AddPair('format', ManifestFormat);
  Manifest.AddPair('puy', P.GetValue<string>('puy'));
  Manifest.AddPair('name', P.GetValue<string>('name'));
  Manifest.AddPair('main', P.GetValue<string>('main'));
  Manifest.AddPair('sources', PathsOf(Sources));
  Manifest.AddPair('data', PathsOf(Data));
  Manifest.AddPair('web', PathsOf(Web));
  Manifest.AddPair('created', P.GetValue<string>('created'));

  var Stream := TBytesStream.Create;
  var Zip := TZipFile.Create;
  Zip.Open(Stream, TZipMode.zmWrite);
  Zip.Add(TEncoding.UTF8.GetBytes(Manifest.Format(2) + #10), ManifestName);
  Zip.Add(BytesOf(P.GetValue('puyToml'), 'puyToml'), 'puy.toml');
  AddFiles(Zip, Sources);
  AddFiles(Zip, Data);
  AddFiles(Zip, Web);
  AddFiles(Zip, Dist);
  Zip.Close;
  Result := TJSONBytes.Create(Copy(Stream.Bytes, 0, Stream.Size));
end;

// zip(files): the zip of `files`, a list of [path, bytes], in that order (the Build of `web` puts
// its folder in one; docs/spec/playground.md 10).
function ZipFiles(const Args: TJSONArray): TJSONValue;
begin
  var Files := FilesOf(Args[0], 'files');
  var Stream := TBytesStream.Create;
  var Zip := TZipFile.Create;
  Zip.Open(Stream, TZipMode.zmWrite);
  AddFiles(Zip, Files);
  Zip.Close;
  Result := TJSONBytes.Create(Copy(Stream.Bytes, 0, Stream.Size));
end;

// [path, bytes] of each of `Paths`, extracted from `Zip` under ExtractRoot and read back.
function Restore(const Zip: TZipFile; const Paths: TArray<string>): TJSONArray;
begin
  Result := TJSONArray.Create;
  for var Path in Paths do
  begin
    // The entry of exactly this name (IndexOf ignores the case, and finds the first one)
    var Index := -1;
    var Names := Zip.FileNames;
    for var I := 0 to High(Names) do
      if Names[I] = Path then
      begin
        Index := I;
        Break;
      end;
    if Index < 0 then
      raise EManifest.Create('invalid ' + ManifestName + ': "' + Path + '" is not in the zip');
    Zip.Extract(Index, ExtractRoot);
    Result.AddElement(
      TJSONArray.Create(
        TJSONString.Create(Path),
        TJSONBytes.Create(TFile.ReadAllBytes(ExtractRoot + '/' + Path))
      )
    );
  end;
end;

// The list of JSON of `Paths`.
function JSONPaths(const Paths: TArray<string>): TJSONArray;
begin
  Result := TJSONArray.Create;
  for var P in Paths do
    Result.Add(P);
end;

// Whether `Path` is in `Paths`.
function Listed(const Path: string; const Paths: TArray<string>): Boolean;
begin
  for var P in Paths do
    if P = Path then
      Exit(True);
  Result := False;
end;

// import(zip): the manifest of the zip, an object with "format", "puy", "name", "main",
// "created" (or null), "sources", "data" and "web" (lists of paths; format 1 has no "web") and
// "skipped" (the number of the files the zip has besides playground.json, puy.toml, dist/ and
// the directories that are not listed, and, in format 1, besides web/, which was the output of
// web then). The zip is kept for restore.
function ImportProject(const Args: TJSONArray): TJSONValue;
begin
  var Zip := TZipFile.Create;
  Zip.Open(TBytesStream.Create(BytesOf(Args[0], 'the zip')), TZipMode.zmRead);
  if Zip.IndexOf(ManifestName) < 0 then
    raise EManifest.Create(
      'the zip has no ' + ManifestName + ': it was not exported by the Playground'
    );
  var Bytes: TBytes;
  Zip.Read(ManifestName, Bytes);
  var Value: TJSONValue;
  try
    Value := TJSONValue.Parse(Bytes);
  except
    on E: Exception do
      raise EManifest.Create('invalid ' + ManifestName + ': ' + E.Message);
  end;
  if not (Value is TJSONObject) then
    raise EManifest.Create('invalid ' + ManifestName + ': it is not an object');
  var M := TJSONObject(Value);
  var Version: Int64;
  if not (M.GetValue('format') is TJSONNumber) or
      not M.GetValue('format').TryGetValue<Int64>(Version) or
      (Version < 1) then
    raise EManifest.Create('invalid ' + ManifestName + ': "format" is not a positive integer');
  // A newer format may have changed the other keys: only the version is read for the message,
  // and only if it is a string
  if Version > ManifestFormat then
  begin
    var Newer: string := '?';
    if M.GetValue('puy') is TJSONString then
      Newer := M.GetValue('puy').Value;
    raise EManifest.Create(
      'the zip was exported by a newer Playground (Puy ' + Newer + ', format ' +
          IntToStr(Version) + '); this Playground reads format ' + IntToStr(ManifestFormat) +
          ' or older'
    );
  end;
  var Puy := ManifestString(M, 'puy');
  var Name := ManifestString(M, 'name');
  var Main := ManifestString(M, 'main');
  var Sources := ManifestPaths(M, 'sources');
  var Data := ManifestPaths(M, 'data');
  var Web: TArray<string> := nil;
  if Version >= 2 then
    Web := ManifestPaths(M, 'web');

  var Project := TJSONObject.Create;
  Project.AddPair('format', Version);
  Project.AddPair('puy', Puy);
  Project.AddPair('name', Name);
  Project.AddPair('main', Main);
  var Created := M.GetValue('created');
  if Created is TJSONString then
    Project.AddPair('created', Created.Value)
  else
    Project.AddPair('created', TJSONNull.Create);
  Project.AddPair('sources', JSONPaths(Sources));
  Project.AddPair('data', JSONPaths(Data));
  Project.AddPair('web', JSONPaths(Web));
  var Skipped := 0;
  for var Entry in Zip.FileNames do
    if (Entry <> ManifestName) and (Entry <> 'puy.toml') and not Entry.StartsWith('dist/') and
        not ((Version = 1) and Entry.StartsWith('web/')) and not Entry.EndsWith('/') and
        not Listed(Entry, Sources) and not Listed(Entry, Data) and not Listed(Entry, Web) then
      Inc(Skipped);
  Project.AddPair('skipped', Skipped);
  Opened := Zip;
  OpenedSources := Sources;
  OpenedData := Data;
  OpenedWeb := Web;
  Result := Project;
end;

// restore(): the files of the manifest import read, an object with "sources", "data" and "web"
// (lists of [path, bytes]).
function RestoreProject: TJSONValue;
begin
  if Opened = nil then
    raise EInvalidOperation.Create('restore: no zip was imported');
  var Files := TJSONObject.Create;
  Files.AddPair('sources', Restore(Opened, OpenedSources));
  Files.AddPair('data', Restore(Opened, OpenedData));
  Files.AddPair('web', Restore(Opened, OpenedWeb));
  Result := Files;
end;

begin
  TBrowser.Expose(
    'export',
    function(const Args: TJSONArray): TJSONValue
    begin
      try
        Result := ExportProject(Args);
      finally
        TBrowser.Stop;
      end;
    end
  );
  // The program goes on after import answered, and ends if it raised
  TBrowser.Expose(
    'import',
    function(const Args: TJSONArray): TJSONValue
    begin
      try
        Result := ImportProject(Args);
      except
        TBrowser.Stop;
        raise;
      end;
    end
  );
  TBrowser.Expose(
    'restore',
    function(const Args: TJSONArray): TJSONValue
    begin
      try
        Result := RestoreProject;
      finally
        TBrowser.Stop;
      end;
    end
  );
  TBrowser.Expose(
    'zip',
    function(const Args: TJSONArray): TJSONValue
    begin
      try
        Result := ZipFiles(Args);
      finally
        TBrowser.Stop;
      end;
    end
  );
  TBrowser.Expose(
    'stop',
    function(const Args: TJSONArray): TJSONValue
    begin
      TBrowser.Stop;
      Result := TJSONNull.Create;
    end
  );
  TBrowser.Run;
end.
