uses
  System.SysUtils;

var Line := '';
for var I := 1 to ParamCount do
  Line := Line + ' ' + ParamStr(I);
WriteLn(GetEnvironmentVariable('GREETING'), Line);
