program ThumbnailServer;

// A server that keeps uploaded photos and answers with thumbnails of them, and a client that
// uses it: Puy.Imaging behind THttpServer. PUT /photos/<name> stores a PNG or a JPEG;
// GET /thumbnails/<name>?size=<pixels> makes a JPEG that fits in a square of that size.
//
// Reading and resizing a large photo takes a while and would stop the other tasks of the
// isolate, so each thumbnail is made in an isolate of its own. The file goes in and only the
// small JPEG comes out; the pixels of the photo never leave the isolate. What comes from outside
// is bounded: the size of the photo in pixels, the memory of the isolate, and the number of
// thumbnails made at the same time. The photos and the thumbnails stay in memory without a limit;
// a real server would keep them elsewhere and bound them too.

uses
  Puy.Imaging,
  Puy.Isolates,
  Puy.Net.Http,
  Puy.Net.HttpClient,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Tasks,
  System.Classes,
  System.Generics.Collections,
  System.SysUtils;

const
  MaxPhotoSide = 16384;
  MaxPhotoPixels = 24000000;
  MaxThumbnailSize = 1024;
  MaxThumbnailsAtOnce = 2;
  MemoryPerThumbnail = 256 * 1024 * 1024;

type
  TPhoto = record
    // Another one for each upload, also under the same name
    Id: Integer;
    Data: TBytes;
  end;

  // The handler runs in one task per connection, all on the same isolate, so the dictionaries
  // need no lock.
  TPhotoServer = class(TRefObject)
  private
    FPhotos: TDictionary<string, TPhoto>;
    FLastId: Integer;
    // '<Id of the photo>/<size>' -> the JPEG
    FThumbnails: TDictionary<string, TBytes>;
    FSlots: TSemaphore;
    function Store(const Name: string; const Data: TBytes): THttpServerResponse;
    function MakeThumbnail(const Photo: TBytes; Size: Integer): TBytes;
    function Thumbnail(const Name, SizeText: string): THttpServerResponse;
  public
    constructor Create;
    destructor Destroy; override;
    function Handle(const Request: THttpServerRequest): THttpServerResponse;
  end;

constructor TPhotoServer.Create;
begin
  inherited Create;
  FPhotos := TDictionary<string, TPhoto>.Create;
  FThumbnails := TDictionary<string, TBytes>.Create;
  FSlots := TSemaphore.Create(MaxThumbnailsAtOnce);
end;

destructor TPhotoServer.Destroy;
begin
  FThumbnails.Free;
  FPhotos.Free;
  inherited;
end;

function TPhotoServer.Store(const Name: string; const Data: TBytes): THttpServerResponse;
begin
  if Name = '' then
    Exit(THttpServerResponse.Text('the photo needs a name', 400));
  // The format and the size are in the first bytes: a file that cannot be used is refused
  // without reading its pixels.
  try
    var Info := TPixelImage.ReadInfo(Data);
    if (Info.Width > MaxPhotoSide) or
        (Info.Height > MaxPhotoSide) or
        (Int64(Info.Width) * Info.Height > MaxPhotoPixels) then
      Exit(THttpServerResponse.Text('the photo is too large', 413));
  except
    on E: EImageError do
      Exit(THttpServerResponse.Text('not a photo: ' + E.Message, 415));
  end;

  // The thumbnails of the photo that had this name are not needed any more
  var Old := Default(TPhoto);
  if FPhotos.TryGetValue(Name, Old) then
    for var Key in FThumbnails.Keys.ToArray do
      if Key.StartsWith(IntToStr(Old.Id) + '/') then
        FThumbnails.Remove(Key);
  Inc(FLastId);
  var Photo := Default(TPhoto);
  Photo.Id := FLastId;
  Photo.Data := Data;
  FPhotos.AddOrSetValue(Name, Photo);
  Result := THttpServerResponse.Text('stored', 201);
end;

function TPhotoServer.MakeThumbnail(const Photo: TBytes; Size: Integer): TBytes;
begin
  var Options := Default(TIsolateOptions);
  Options.Name := 'thumbnail';
  Options.MemoryLimit := MemoryPerThumbnail;
  Result :=
      TIsolate.Run<TBytes>(
        function: TBytes
        begin
          var Reading := Default(TImageReadOptions);
          Reading.Limits.MaxSide := MaxPhotoSide;
          Reading.Limits.MaxPixels := MaxPhotoPixels;
          Result := TPixelImage.Decode(Photo, Reading).ResizeToFit(Size, Size).EncodeJpeg;
        end,
        Options
      ).Value;
end;

function TPhotoServer.Thumbnail(const Name, SizeText: string): THttpServerResponse;
begin
  var Size := StrToIntDef(SizeText, 0);
  if (Size < 1) or (Size > MaxThumbnailSize) then
    Exit(THttpServerResponse.Text(Format('size must be 1 to %d', [MaxThumbnailSize]), 400));
  var Photo := Default(TPhoto);
  if not FPhotos.TryGetValue(Name, Photo) then
    Exit(THttpServerResponse.Text('no such photo', 404));

  var Key := IntToStr(Photo.Id) + '/' + IntToStr(Size);
  var Jpeg: TBytes := nil;
  var FromCache := FThumbnails.TryGetValue(Key, Jpeg);
  if not FromCache then
  begin
    // An exception of the isolate arrives here with its own class
    try
      FSlots.Acquire;
      try
        // Another task may have made it while this one waited
        FromCache := FThumbnails.TryGetValue(Key, Jpeg);
        if not FromCache then
        begin
          Jpeg := MakeThumbnail(Photo.Data, Size);
          // Another photo may have taken the name in the meantime
          var Current := Default(TPhoto);
          if FPhotos.TryGetValue(Name, Current) and (Current.Id = Photo.Id) then
            FThumbnails.AddOrSetValue(Key, Jpeg);
        end;
      finally
        FSlots.Release;
      end;
    except
      on E: EImageError do
        Exit(THttpServerResponse.Text('the photo is broken: ' + E.Message, 422));
      on E: EOutOfMemory do
        Exit(THttpServerResponse.Text('the photo needs too much memory', 503));
    end;
  end;
  Result := THttpServerResponse.Bytes(Jpeg, 'image/jpeg');
  if FromCache then
    Result.WithHeader('X-Cache', 'hit')
  else
    Result.WithHeader('X-Cache', 'miss');
end;

function TPhotoServer.Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path.StartsWith('/photos/') then
  begin
    if Request.Method <> 'PUT' then
      Exit(THttpServerResponse.Text('method not allowed', 405).WithHeader('Allow', 'PUT'));
    Exit(Store(Request.Path.Substring(Length('/photos/')), Request.ContentAsBytes));
  end;
  if Request.Path.StartsWith('/thumbnails/') then
  begin
    if Request.Method <> 'GET' then
      Exit(THttpServerResponse.Text('method not allowed', 405).WithHeader('Allow', 'GET'));
    Exit(
      Thumbnail(Request.Path.Substring(Length('/thumbnails/')), Request.QueryParam('size'))
    );
  end;
  Result := THttpServerResponse.Text('not found', 404);
end;

// A picture instead of a photo from a camera: a few colors, enlarged into smooth shades.
function Landscape(Width, Height: Integer): TPixelImage;
begin
  var Colors := TPixelImage.Create(6, 4);
  for var Y := 0 to Colors.Height - 1 do
    for var X := 0 to Colors.Width - 1 do
      if Y < 2 then
        Colors.Colors[X, Y] := TRgbaColor.Create(90 + 20 * X, 140 + 15 * X, 230 - 40 * Y)
      else
        Colors.Colors[X, Y] := TRgbaColor.Create(40 + 10 * X, 120 - 25 * (Y - 2), 60);
  Result := Colors.Resize(Width, Height);
end;

var
  Base: string;
  Client: THTTPClient;

procedure Upload(const Name: string; const Data: TBytes);
begin
  var Response := Client.Put(Base + '/photos/' + Name, TBytesStream.Create(Data));
  WriteLn('PUT ', Name, ': ', Response.StatusCode, ' ', Response.ContentAsString);
end;

procedure Show(const Query: string);
begin
  var Response := Client.Get(Base + '/thumbnails/' + Query);
  Write('GET ', Query, ': ', Response.StatusCode, ' ');
  if Response.StatusCode <> 200 then
  begin
    WriteLn(Response.ContentAsString);
    Exit;
  end;
  var Jpeg := Response.ContentAsBytes;
  var Info := TPixelImage.ReadInfo(Jpeg);
  WriteLn(
    Format(
      '%d x %d, %d bytes, cache %s',
      [Info.Width, Info.Height, Length(Jpeg), Response.HeaderValue('X-Cache')]
    )
  );
end;

begin
  var Photos := TPhotoServer.Create;
  var Server := THttpServer.Create(Photos.Handle);
  Server.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  Base := 'http://' + Server.LocalEndPoints[0].ToString;
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end
  );
  Client := THTTPClient.Create;
  Client.ProxySettings := TProxySettings.None;

  var Lake := Landscape(600, 400);
  Upload('lake', Lake.EncodeJpeg);
  Upload('tower', Lake.Rotate90.EncodePng);
  Upload('notes', TEncoding.UTF8.GetBytes('just some text'));
  // Only the first half: the size can still be read, but not the pixels
  var Half := Lake.EncodePng;
  SetLength(Half, Length(Half) div 2);
  Upload('half', Half);
  Upload('strip', TPixelImage.Create(20000, 1).EncodePng);

  Show('lake?size=150');
  Show('lake?size=150');
  Show('tower?size=150');
  // It fits already, so it keeps its size
  Show('lake?size=1000');
  Show('lake?size=5000');
  Show('sea?size=150');
  Show('half?size=150');

  Server.Shutdown;
  Running.Wait;
  WriteLn('server stopped');
end.
