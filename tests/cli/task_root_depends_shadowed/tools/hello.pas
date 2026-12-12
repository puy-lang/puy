var Line := 'hello from the root';
for var I := 1 to ParamCount do
  Line := Line + ' ' + ParamStr(I);
WriteLn(Line);
