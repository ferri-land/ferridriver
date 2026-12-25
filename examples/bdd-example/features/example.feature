Feature: Example Domain
  The built-in steps next to steps of the suite. The page is served from a
  pinned copy: the live site asks not to be used for testing.

  Background:
    Given requests to "https://example.com/**" are answered with the file "fixtures/example-domain.html"

  Scenario: The page loads
    Given I am on the example page
    Then I should see the example heading
    And the page title should be "Example Domain"
    And I should be on "https://example.com"

  Scenario: A step keeps values for later ones
    Given I am on the example page
    When I store the page info
    Then the page title should be "$page_title"

  Scenario: What is on the page
    Given I am on "https://example.com"
    Then I should see the "Example Domain" heading
    And I should see "for use in"
    But I should not see the "Sign in" button
