program GreetingsI18n;

// Inbox notices in the reader's language: resourcestring and TrN translated through Japanese and
// English PO catalogs, a default language, a language picked from an Accept-Language header,
// and the original text for a language without a catalog.

uses
  Puy.Translations,
  System.SysUtils;

resourcestring
  SGreeting = 'Hello, %s!';
  SNoMessages = 'Your inbox is empty.';
  SSignature = 'The Puy team';

const
  // The catalogs would normally be ja.po and en.po in a directory read by LoadDirectory. A
  // resourcestring is looked up under its full name as the context.
  JapaneseCatalog =
      'msgid ""'#10 +
      'msgstr ""'#10 +
      '"Language: ja\n"'#10 +
      '"Plural-Forms: nplurals=1; plural=0;\n"'#10 +
      #10 +
      'msgctxt "GreetingsI18n.SGreeting"'#10 +
      'msgid "Hello, %s!"'#10 +
      'msgstr "%s さん、こんにちは！"'#10 +
      #10 +
      'msgctxt "GreetingsI18n.SNoMessages"'#10 +
      'msgid "Your inbox is empty."'#10 +
      'msgstr "新しいメッセージはありません。"'#10 +
      #10 +
      'msgctxt "GreetingsI18n.SSignature"'#10 +
      'msgid "The Puy team"'#10 +
      'msgstr "Puy チーム"'#10 +
      #10 +
      'msgid "You have %d new message."'#10 +
      'msgid_plural "You have %d new messages."'#10 +
      'msgstr[0] "新しいメッセージが %d 件あります。"'#10;

  // The English catalog only rewords some of the source texts; the rest fall back to the
  // original.
  EnglishCatalog =
      'msgid ""'#10 +
      'msgstr ""'#10 +
      '"Language: en\n"'#10 +
      '"Plural-Forms: nplurals=2; plural=(n != 1);\n"'#10 +
      #10 +
      'msgctxt "GreetingsI18n.SGreeting"'#10 +
      'msgid "Hello, %s!"'#10 +
      'msgstr "Hi %s, welcome back!"'#10 +
      #10 +
      'msgid "You have %d new message."'#10 +
      'msgid_plural "You have %d new messages."'#10 +
      'msgstr[0] "One new message is waiting for you."'#10 +
      'msgstr[1] "%d new messages are waiting for you."'#10;

type
  TReader = record
    Name: string;
    AcceptLanguage: string;
    Unread: Integer;
  end;

function Reader(const Name, AcceptLanguage: string; Unread: Integer): TReader;
begin
  Result := Default(TReader);
  Result.Name := Name;
  Result.AcceptLanguage := AcceptLanguage;
  Result.Unread := Unread;
end;

// Builds the notice in the current language: the language of the running task inside
// WithLanguage, the default language outside it.
function Notice(const Name: string; Unread: Integer): string;
begin
  Result := Format(SGreeting, [Name]) + ' ';
  if Unread = 0 then
    Result := Result + SNoMessages
  else
    Result := Result +
        Format(
          TrN(
            'You have %d new message.',
            'You have %d new messages.',
            Unread
          ),
          [Unread]
        );
  Result := Result + ' -- ' + SSignature;
end;

procedure ShowLanguage(const Title: string);
var
  Lang: string;
begin
  Lang := TTranslations.CurrentLanguage;
  if Lang = '' then
    Lang := '(original)';
  WriteLn(Title, ' [', Lang, ']');
end;

const
  DefaultLanguages: array[0..2] of string = ('', 'ja', 'en');
  UnreadCounts: array[0..2] of Integer = (0, 1, 4);

var
  Readers: TArray<TReader>;

begin
  TTranslations.LoadText('ja', JapaneseCatalog);
  TTranslations.LoadText('en', EnglishCatalog);
  WriteLn('Catalogs: ', string.Join(', ', TTranslations.Languages));
  WriteLn;

  // The same notice under each default language
  for var Lang in DefaultLanguages do
  begin
    TTranslations.DefaultLanguage := Lang;
    ShowLanguage('Default language');
    for var Unread in UnreadCounts do
      WriteLn('  ', Notice('Aiko', Unread));
  end;
  WriteLn;

  // Each reader's notice in the language their client asks for. The default stays English;
  // WithLanguage changes the language for the call only.
  Readers := [
    Reader('Haruto', 'ja-JP,ja;q=0.9,en;q=0.8', 3),
    Reader('Olivia', 'en-GB,en;q=0.7', 1),
    Reader('Lucas', 'pt-BR,fr;q=0.5', 2),
    Reader('Mei', 'zh-TW;q=0.9, ja;q=0.4', 0)
  ];
  for var R in Readers do
  begin
    var Lang := TTranslations.Negotiate(R.AcceptLanguage, 'en');
    TTranslations.WithLanguage(
      Lang,
      procedure
      begin
        ShowLanguage(R.Name + ' (' + R.AcceptLanguage + ')');
        WriteLn('  ', Notice(R.Name, R.Unread));
      end
    );
  end;
  ShowLanguage('Back to the default');
  WriteLn;

  // A language without a catalog gives the original text; the function form returns a value
  var German := TTranslations.WithLanguage<string>(
    'de',
    function: string
    begin
      Result := Notice('Lena', 2);
    end
  );
  WriteLn('de available: ', TTranslations.IsAvailable('de'));
  WriteLn('  ', German);
end.
