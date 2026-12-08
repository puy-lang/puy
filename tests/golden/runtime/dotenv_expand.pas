program DotEnvExpand;

// Expansion is opt-in and sees earlier values, then the isolate environment, only once.
uses System.SysUtils, Puy.DotEnv, Puy.OS;

procedure ShowError(const Text: string; const Options: TDotEnvOptions);
begin
  try
    TDotEnv.Parse(Text, Options);
    WriteLn('no error');
  except
    on E: EDotEnvParseError do
      WriteLn(E.Line, ':', E.Column, ' ', E.Message);
  end;
end;

begin
  const Text = 'A=$PUY_DOTENV_HOST'#10'B=${A}:$A'#10 +
    'PUY_DOTENV_HOST=local'#10'C=$PUY_DOTENV_HOST'#10 +
    'D=$PUY_DOTENV_LATER/$PUY_DOTENV_MISSING'#10'PUY_DOTENV_LATER=after'#10 +
    'A=$A:again'#10'X=''$A ${A}'''#10'Y="\$A/$A"'#10 +
    'LITERAL=a$ b/$1/$'#10'UNCHANGED=$PUY_DOTENV_DOLLAR'#10 +
    'PUY_DOTENV_EMPTY='#10'EMPTY_REF=$PUY_DOTENV_EMPTY';
  SetEnvironmentVariable('PUY_DOTENV_HOST', ' host ');
  SetEnvironmentVariable('PUY_DOTENV_DOLLAR', '$A');
  SetEnvironmentVariable('PUY_DOTENV_EMPTY', 'env');
  RemoveEnvironmentVariable('PUY_DOTENV_LATER');
  RemoveEnvironmentVariable('PUY_DOTENV_MISSING');

  var Env := TDotEnv.Parse(Text);
  WriteLn('default: [', Env.Values['B'], '] [', Env.Values['Y'], ']');
  var Options := TDotEnvOptions.Default;
  Options.Expand := True;
  Env := TDotEnv.Parse(Text, Options);
  for var Key in Env.Keys do
    WriteLn(Key, '=[', Env[Key], ']');

  ShowError('A=before'#10'B=xx${A # tail', Options);
  ShowError('A="prefix'#10'${A"', Options);
  ShowError('A="${A:-d}"', Options);
  ShowError('A=${}', Options);
end.
