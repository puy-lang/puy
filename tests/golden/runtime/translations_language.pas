program TranslationsLanguage;

// The language of the running task (Puy.Translations README 5): WithLanguage chooses it for its
// procedure only, the inner one wins when nested, and it is restored when the procedure raises.
// An empty language inside WithLanguage is the isolate's default. The tasks started inside copy
// the language when they start (Future and Detached); a later change does not reach them, and
// a task started outside reads the default. A started task runs only when the starting one waits,
// so it runs after the change of language. The function overload returns its result.

uses
  System.SysUtils, Puy.Tasks, Puy.Translations;

resourcestring
  SHello = 'Hello';

procedure Show(const Where: string);
begin
  WriteLn(Where, ': ', SHello, ' [', TTranslations.CurrentLanguage, ']');
end;

begin
  TTranslations.LoadText('fr', 'msgctxt "TranslationsLanguage.SHello"'#10'msgid "Hello"'#10'msgstr "Bonjour"'#10);
  TTranslations.LoadText('de', 'msgctxt "TranslationsLanguage.SHello"'#10'msgid "Hello"'#10'msgstr "Hallo"'#10);
  TTranslations.DefaultLanguage := 'de';
  Show('default');
  TTranslations.WithLanguage('fr',
    procedure
    begin
      Show('fr');
      TTranslations.WithLanguage('xx', procedure begin Show('xx') end);
      TTranslations.WithLanguage('', procedure begin Show('empty') end);
      Show('fr again');
    end);
  Show('after');

  try
    TTranslations.WithLanguage('fr',
      procedure
      begin
        raise EInvalidOperation.Create('failed');
      end);
  except
    on E: EInvalidOperation do
      Show('after ' + E.Message);
  end;

  WriteLn(TTranslations.WithLanguage<string>('fr',
    function: string
    begin
      Result := SHello;
    end));

  var Outside: IFuture<string> := nil;
  TTranslations.WithLanguage('fr',
    procedure
    begin
      var F := TTask.Future<string>(
        function: string
        begin
          Result := SHello + ' [' + TTranslations.CurrentLanguage + ']';
        end);
      var D := TTask.Detached<string>(
        function: string
        begin
          Result := SHello;
        end);
      TTranslations.WithLanguage('de',
        procedure
        begin
          WriteLn('future: ', F.Value);
        end);
      WriteLn('detached: ', D.Value);
    end);
  Outside := TTask.Future<string>(
    function: string
    begin
      Result := SHello;
    end);
  WriteLn('outside: ', Outside.Value);
end.
