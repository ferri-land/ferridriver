Feature: But keyword
  But goes on from the step before it, as And does.

  Scenario: What is there and what is not
    Given I am on "/example-domain.html"
    Then I should see the "Example Domain" heading
    But I should not see "Missing Content"
    And the page title should contain "Example"
