Feature: Steps in TypeScript
  They are used next to the built-in ones.

  Scenario: A step of the suite
    Given I am on a blank page
    Then I should be on "about:blank"

  Scenario: A step that takes an element
    Given I am on "/forms.html"
    When I hurriedly click the "Register" button
    Then the "Full Name" field should be focused
