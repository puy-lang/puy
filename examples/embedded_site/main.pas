program Main;

// Tries the example site without a browser: starts the server of `bin/site.pas` on a free port
// of the loopback interface, asks for a few paths, and stops it. Run it with `puy run main.pas`;
// serve the site with `puy run bin/site.pas`, or build one executable with `puy build`.

uses
  Puy.Net.HttpClient,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Resources,
  Puy.Tasks,
  SiteRoutes,
  System.SysUtils;

// Asks for Path and shows the answer; a status other than Expected stops the program, so the
// example fails when the site is not served as it should be
procedure Show(const Client: THTTPClient; const Base, Path: string; Expected: Integer);
begin
  var Response := Client.Get(Base + Path);
  if Response.StatusCode <> Expected then
    raise Exception.CreateFmt('%s: expected %d, got %d', [Path, Expected, Response.StatusCode]);
  var Line := Format('%-22s %d %s', [Path, Response.StatusCode, Response.MimeType]);
  // Only a built executable keeps the files as gzip; `puy run` reads them from the disk
  var Encoding := Response.HeaderValue('Content-Encoding');
  if Encoding <> '' then
    Line := Line + ' (' + Encoding + ')';
  WriteLn(Line);
  if Response.MimeType = 'text/plain' then
    WriteLn('    ', Response.ContentAsString);
end;

begin
  WriteLn('files of the site:');
  for var Entry in TResources.Catalog('site') do
    WriteLn('    ', Entry.Name);

  var Server := THttpServer.Create(SiteHandler());
  Server.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  var Base := 'http://' + Server.LocalEndPoints[0].ToString;
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end
  );

  var Client := THTTPClient.Create;
  // Files of the site
  Show(Client, Base, '/', 200);
  Show(Client, Base, '/app.js', 200);
  Show(Client, Base, '/app.css', 200);
  // Screens of the page: no file has these paths, so they get index.html
  Show(Client, Base, '/about', 200);
  Show(Client, Base, '/notes/2', 200);
  // A missing asset is not answered with the page
  Show(Client, Base, '/missing.js', 404);
  // The API
  Show(Client, Base, '/api/greeting?name=Puy', 200);
  Show(Client, Base, '/api/unknown', 404);

  Server.Shutdown;
  Running.Wait;
  WriteLn('server stopped');
end.
