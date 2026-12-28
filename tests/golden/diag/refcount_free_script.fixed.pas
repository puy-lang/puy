// The body of the `try..finally` stays where it is: at the top level of a script, `Hello` would
// clash with the routine declared after it (objects.md 3.2).
uses System.Classes;
var F := TMemoryStream.Create;
try
  var Hello := 2;
  WriteLn(Hello);
finally
  F := nil;
end;
procedure Hello;
begin
end;
