// The units of the direct dependencies are used; the warnings of the path dependency are
// shown, with `--dependency-warnings` also those of the
// packages from the repository, never as errors
uses Acme.Json, Acme.Util;

WriteLn(Quote('hi'), ' ', Twice(21));
