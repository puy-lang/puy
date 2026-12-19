program Playground;

// Serves the Playground (the compiler, the formatter and the browser runtime in one module that
// runs in the page) until SIGINT or SIGTERM (Ctrl+C, or `docker stop`). The page, its glue, the
// modules and the examples are in `site/`, which `puy build` puts inside the executable, so the
// one file serves all of it (docs/guide/embedded-site.md 7). `site/` is not in the repository:
// copy what crates/puy-playground/js/assemble.mjs writes there first.
//
//   puy run bin/playground.pas                 # http://localhost:8080, the site read from the disk
//   puy build && ./dist/linux-x64/playground   # the same, from the executable alone
//
// The port is the PORT environment variable, or 8080 (0 takes a free one).

uses
  Puy.Net.HttpServer,
  Puy.Resources,
  System.SysUtils;

begin
  // Without the site there is nothing to serve: say how to get it, and stop
  if not TResources.Exists('site/index.html') then
  begin
    WriteLn(
      ErrOutput,
      'no site/index.html: copy the Playground''s site to site/ first ',
      '(docs/guide/embedded-site.md 7)'
    );
    Halt(1);
  end;
  var Options := THttpFileHandlerOptions.Default;
  // Ask the browser to check again each time: the ETag (SHA-256 of the embedded file) makes
  // that cheap (304), and a new build is seen at once
  Options.CacheControl := 'no-cache';
  var Server := THttpServer.Create(THttpFileHandler.Create(TResources.FileSystem, 'site', Options));
  // `[::]`, which also takes IPv4 (or `0.0.0.0` where the system has no IPv6)
  Server.Listen(StrToIntDef(GetEnvironmentVariable('PORT'), 8080));
  WriteLn('serving the Playground on port ', Server.LocalEndPoints[0].Port);
  Flush(Output);
  // Until SIGINT or SIGTERM: stops taking connections, lets the requests in progress end, and
  // returns
  Server.Run;
  WriteLn('stopped');
end.
