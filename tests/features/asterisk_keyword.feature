Feature: Asterisk keyword
  A * stands in for any keyword.

  Scenario: Only asterisks
    * I am on "/example-domain.html"
    * the page title should contain "Example"
    * I should see the "Example Domain" heading

  Scenario: Among other keywords
    Given I am on "/example-domain.html"
    * I should see the "Example Domain" heading
    Then the page title should be "Example Domain"
    * I should be on "/example-domain.html"
