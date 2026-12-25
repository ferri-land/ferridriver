Feature: Background

  Background:
    Given I am on "/example-domain.html"

  Scenario: The title of the page
    Then the page title should be "Example Domain"

  Scenario: The heading of the page
    Then I should see the "Example Domain" heading

  Scenario: The address of the page
    Then I should be on "/example-domain.html"
