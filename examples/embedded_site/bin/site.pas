program Site;

// Serves the example site until SIGINT or SIGTERM (Ctrl+C, or `docker stop`). `puy build` makes
// one executable that holds the site, so it can be copied alone into a container image (see the
// Dockerfile next to this package's `puy.toml`).
//
//   puy run bin/site.pas                 # http://localhost:8080, the site read from the disk
//   puy build && ./dist/linux-x64/site   # the same, from the executable alone
//
// The port is the PORT environment variable, or 8080.

uses
  Puy.Net.HttpServer,
  SiteRoutes,
  System.SysUtils;

begin
  var Port := StrToIntDef(GetEnvironmentVariable('PORT'), 8080);
  var Server := THttpServer.Create(SiteHandler());
  // `[::]`, which also takes IPv4 (or `0.0.0.0` where the system has no IPv6)
  Server.Listen(Port);
  WriteLn('serving the site on port ', Server.LocalEndPoints[0].Port);
  Flush(Output);
  // Until SIGINT or SIGTERM: stops taking connections, lets the requests in progress end, and
  // returns
  Server.Run;
  WriteLn('stopped');
end.
