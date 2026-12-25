Feature: Navigation

  Scenario: Go somewhere and come back
    Given I am on "/example-domain.html"
    When I go to "/domain-info.html"
    Then I should be on "/domain-info.html"
    When I go back
    Then I should be on "/example-domain.html"
    When I go forward
    Then the page title should be "Domain information"

  Scenario: Reload
    Given I am on "/counter.html"
    When I click the "+1" button
    And I reload the page
    Then the element "#display" should have the text "0"
