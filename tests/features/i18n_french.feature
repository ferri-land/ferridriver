# language: fr
Fonctionnalité: Mots-clés en français

  Scénario: Le titre de la page
    Soit I am on "/example-domain.html"
    Alors the page title should contain "Example"
    Et I should see the "Example Domain" heading
    Mais I should not see "Missing Content"
