unit SiteRoutes;

// The routes of the example site: a small API under `/api/`, and the files of `site/` (embedded
// in the executable by `puy build`) for every other path. A path that names no file gets
// `site/index.html`, so the page's own script can show the screen for `/about` or `/notes/2`
// when it is opened directly or reloaded.

interface

uses
  Puy.Net.HttpServer;

function SiteHandler: THttpHandler;

implementation

uses
  Puy.Resources,
  System.SysUtils;

function SiteHandler: THttpHandler;
begin
  var Options := THttpFileHandlerOptions.Default;
  // A path without a file (`/about`, `/notes/2`) gets `site/index.html`; a missing asset
  // (`/missing.js`) is still 404
  Options.ServeIndexForMissing := True;
  // Ask the browser to check again each time: the ETag makes that cheap (304)
  Options.CacheControl := 'no-cache';
  var Files := THttpFileHandler.Create(TResources.FileSystem, 'site', Options);
  Result :=
      function(const Request: THttpServerRequest): THttpServerResponse
      begin
        // The API is matched first, so an unknown API path is a 404 and not the page
        if Request.Path = '/api/greeting' then
        begin
          var Name := Request.QueryParam('name');
          if Name = '' then
            Name := 'visitor';
          Exit(THttpServerResponse.Text('Hello, ' + Name + ', from Pascal!'));
        end;
        if Request.Path.StartsWith('/api/') then
          Exit(THttpServerResponse.Text('no such API: ' + Request.Path, 404));
        Result := Files(Request);
      end;
end;

end.
